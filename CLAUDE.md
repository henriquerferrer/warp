# Warp dev workflow

Local-only notes for working in this repo. Aimed at fast iteration on the
client; not a substitute for the public docs at <https://docs.warp.dev>.

## One-time setup

```bash
brew install llvm sccache
./script/dev-setup.sh
```

The setup script is idempotent and:

- installs `cargo-watch` via `cargo install` if missing,
- detects the brew-installed `lld` binary and writes a `[target.'cfg(target_os = "macos")']` block into `~/.cargo/config.toml` so cargo links with lld (typically halves link time),
- detects `sccache` and writes `[build] rustc-wrapper = "sccache"` into the same `~/.cargo/config.toml` (cargo respects this globally — **no shell rc edit, no env var to remember**),
- prints the recommended dev loops at the end.

Re-run anytime; nothing is duplicated.

The repo's tracked `.cargo/config.toml` is intentionally **not** modified by these tweaks — they live in your user-global config so contributors who skip the setup script don't get build failures from a missing linker / wrapper.

## Pick the right loop for the task

Compile time scales with how much of the crate graph the change touches. Pick the smallest loop that exercises what you're changing:

| Task | Command | Cycle |
|---|---|---|
| Tune rail tile size, hover, accent styling | `cargo watch -x 'run --example rail-playground --package warpui'` | **~1.5 s** |
| Algorithm / model logic in `app/src/workspace/rail/` | `cargo watch -x 'test -p warp --lib rail'` | 1–2 s |
| Type-check only (does this still compile?) | `cargo watch -x 'check -p warp'` | 5–15 s |
| Full app verification (real terminal, real persistence) | `cargo watch -x 'run --bin warp-oss --features gui'` | 30–90 s incremental |

`script/run` is heavyweight on macOS — it calls `script/macos/run` which builds a `.app` bundle (codesigning, plist updates, dsymutil). For UI iteration, prefer the raw `cargo run --bin warp-oss --features gui` invocation above. The `.app` bundle only matters for behaviors gated on Dock activation / NSWorkspace.

## Rail-playground

`crates/warpui/examples/rail-playground/` is a standalone visual mock of the projects rail (Inbox + 4 mock pinned projects + `+` button). It depends only on `warpui` + `warpui_core` so it recompiles in ~1.5 s instead of the 30–90 s a full `app` rebuild takes.

Workflow:

1. Edit constants in `examples/rail-playground/root_view.rs` (e.g. `RAIL_HOVER_TILE_OPACITY`, `RAIL_ITEM_SIZE`) — cargo-watch reruns the example in ~1.5 s.
2. Once values look right, copy them to the matching constant in `app/src/workspace/rail/view.rs` and verify in a full `warp-oss` run.

Limitations: the playground is **not a unit-tested mirror**. Theme colors are hardcoded approximations of the dark-theme tokens (`internal_colors::fg_overlay_*`, `theme.accent()`). The pin dialog isn't reproduced (its `EditorView` wiring needs the app graph). Intended scope is hover, sizing, accent, and `+` button iteration only.

## Worktree split

Two git worktrees are checked out under `/Users/henrique/Documents/`:

- `warp` → `main` branch. Used for small fixes that should land directly on `main`.
- `warp-projects-rail` → `feature/projects-rail` branch. All rail work happens here.

Run `git worktree list` to confirm. When a feature branch lands, prune its worktree with `git worktree remove <path>`.

## Project layout pointers

- `app/src/workspace/rail/` — Projects Rail implementation (view, model, telemetry, pin dialog, tests).
- `app/src/workspace/view.rs` — Workspace shell (per-window). 23k+ lines; navigate with `grep -n` rather than reading top-to-bottom.
- `crates/warpui_core` — MIT-licensed UI framework (rendering, layout, fonts, events). Self-contained.
- `crates/warpui` — MIT-licensed platform glue (macOS / Linux / Windows windowing). Examples live under `crates/warpui/examples/<name>/main.rs`.
- `crates/persistence` — Diesel + SQLite. Migrations under `crates/persistence/migrations/`.
- `crates/ai` — Server-coupled AI features (codebase indexing scope, agent payloads, BYO API keys). Login-gated.

## Conventions

- Reuse `ButtonVariant` themes from `crates/warpui_core/src/ui_components/button.rs` (`Basic`, `Accent`, `Outlined`, `Text`, …) rather than defining new themes — see `.claude/skills/warp-ui-guidelines/SKILL.md`.
- Don't hardcode `ColorU::new(...)` in production code; reach for theme accessors (`theme.accent()`, `theme.main_text_color()`, `internal_colors::fg_overlay_*`).
- `MouseStateHandle` must be persisted across renders (cache on the parent view), not constructed per render — `Arc<Mutex<MouseState>>` defaulted each frame snaps hover state back to false. See the `RailViewState::tile_hover_states` map in `app/src/workspace/rail/view.rs` for the pattern.
- For UI changes that ship to users, attach a screenshot or short screen recording to the PR (per `docs/skills/...`).

## Ignored test failures

Running the full `cargo test -p warp --lib` suite produces ~10 failures from
parallel-execution flakiness in `terminal::view::tests`, `settings::init::tests`,
and `workspace::view::tests::test_terminal_model_isnt_leaked`. These are
**pre-existing on `feature/projects-rail` and reproduce on commits that pre-date
the rail work** — they're not regressions and not caused by anything in this
branch. Run a narrowed filter (e.g. `cargo test -p warp --lib rail`) to verify
the work you actually changed.
