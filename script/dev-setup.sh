#!/usr/bin/env bash
#
# Optional dev tooling for faster iteration on the warp client.
# Idempotent: re-run anytime. Skips anything already installed.
#
# Installs:
#   - cargo-watch  (auto-rebuild on file change)        [via cargo install]
#   - lld          (faster linker, halves link time)    [via brew]
#   - sccache      (cross-build compile cache)          [via brew]
#
# Wires up:
#   - opt-in lld linker block in your *user-global* ~/.cargo/config.toml
#     (kept out of the project's .cargo/config.toml so contributors who
#     skip this script don't get build failures from a missing linker)
#   - opt-in `[build] rustc-wrapper = "sccache"` in the same file
#     (cargo respects this globally; no shell rc modification needed)
#
# After running, the recommended dev loop is:
#
#   cargo watch -x 'run --bin warp-oss --features gui'
#
# which auto-rebuilds and relaunches the OSS binary on each save,
# skipping the heavy script/macos/run .app bundling step.

set -euo pipefail

bold() { printf '\033[1m%s\033[0m\n' "$*"; }
note() { printf '  • %s\n' "$*"; }
warn() { printf '\033[33m  ! %s\033[0m\n' "$*"; }
ok()   { printf '\033[32m  ✓ %s\033[0m\n' "$*"; }

bold "warp dev setup"

# ─── cargo-watch ─────────────────────────────────────────────────────
if command -v cargo-watch >/dev/null 2>&1; then
  ok "cargo-watch already installed"
else
  note "installing cargo-watch via cargo (this can take a few minutes)…"
  cargo install cargo-watch
  ok "cargo-watch installed"
fi

# ─── lld (via Homebrew llvm) ─────────────────────────────────────────
if [[ "$(uname -s)" == "Darwin" ]]; then
  LLD_PATH="/opt/homebrew/opt/llvm/bin/ld64.lld"
  # Apple Silicon default brew prefix is /opt/homebrew; Intel Macs use /usr/local.
  if [[ ! -x "$LLD_PATH" ]] && [[ -x "/usr/local/opt/llvm/bin/ld64.lld" ]]; then
    LLD_PATH="/usr/local/opt/llvm/bin/ld64.lld"
  fi

  if [[ -x "$LLD_PATH" ]]; then
    ok "lld present at $LLD_PATH"
  else
    if command -v brew >/dev/null 2>&1; then
      warn "lld not found. Install with:  brew install llvm"
      warn "(then re-run this script to wire up the user-global config)"
    else
      warn "Homebrew not found. Install brew, then run: brew install llvm"
    fi
  fi

  USER_CARGO_CONFIG="${HOME}/.cargo/config.toml"
  if [[ -x "$LLD_PATH" ]]; then
    if grep -q "fuse-ld=${LLD_PATH}" "$USER_CARGO_CONFIG" 2>/dev/null; then
      ok "lld already wired in $USER_CARGO_CONFIG"
    else
      mkdir -p "$(dirname "$USER_CARGO_CONFIG")"
      cat >> "$USER_CARGO_CONFIG" <<EOF

# Added by warp/script/dev-setup.sh — use lld for faster link
[target.'cfg(target_os = "macos")']
rustflags = ["-C", "link-arg=-fuse-ld=${LLD_PATH}"]
EOF
      ok "wrote lld block to $USER_CARGO_CONFIG"
    fi
  fi
fi

# ─── sccache ─────────────────────────────────────────────────────────
USER_CARGO_CONFIG="${HOME}/.cargo/config.toml"
if command -v sccache >/dev/null 2>&1; then
  ok "sccache installed at $(command -v sccache)"
  # Wire sccache into ~/.cargo/config.toml under [build] rustc-wrapper.
  # Cargo reads this globally for every Rust build — no shell rc edit
  # needed, no env var to remember to export.
  if grep -q '^rustc-wrapper *= *"sccache"' "$USER_CARGO_CONFIG" 2>/dev/null \
     || grep -q "^rustc-wrapper *= *['\"]$(command -v sccache)['\"]" "$USER_CARGO_CONFIG" 2>/dev/null; then
    ok "sccache already wired in $USER_CARGO_CONFIG"
  else
    mkdir -p "$(dirname "$USER_CARGO_CONFIG")"
    # If [build] already exists in the file, append rustc-wrapper to it; otherwise add a fresh block.
    if grep -q '^\[build\]' "$USER_CARGO_CONFIG" 2>/dev/null; then
      # Insert `rustc-wrapper = "sccache"` immediately after the [build] header.
      tmp="$(mktemp)"
      awk '
        BEGIN { inserted = 0 }
        /^\[build\]/ && !inserted { print; print "rustc-wrapper = \"sccache\""; inserted = 1; next }
        { print }
      ' "$USER_CARGO_CONFIG" > "$tmp"
      mv "$tmp" "$USER_CARGO_CONFIG"
      ok "added rustc-wrapper to existing [build] in $USER_CARGO_CONFIG"
    else
      cat >> "$USER_CARGO_CONFIG" <<'EOF'

# Added by warp/script/dev-setup.sh — use sccache for cross-build caching
[build]
rustc-wrapper = "sccache"
EOF
      ok "wrote [build] rustc-wrapper block to $USER_CARGO_CONFIG"
    fi
  fi
else
  if command -v brew >/dev/null 2>&1; then
    warn "sccache not found. Install with:  brew install sccache"
    warn "(then re-run this script to wire it into ~/.cargo/config.toml)"
  else
    warn "Install sccache via your package manager (cargo install sccache also works)"
  fi
fi

bold "done"
cat <<'EOF'

Recommended dev loops:

  # Auto-rebuild + relaunch on save (skips .app bundling)
  cargo watch -x 'run --bin warp-oss --features gui'

  # Tight loop for model/algorithm changes (1-2s cycle)
  cargo watch -x 'test -p warp --lib rail'

  # UI iteration on the rail in isolation (5-10s cycle, no app rebuild)
  cargo run --example rail-playground --package warpui

EOF
