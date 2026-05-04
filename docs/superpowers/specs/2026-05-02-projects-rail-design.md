# Projects Rail — Design Spec

**Status:** Approved (brainstorming complete; awaiting plan)
**Date:** 2026-05-02
**Author:** Henrique Ferrer (with Claude)

## Problem

A user with several active projects in a single Warp window today sees a single mixed list of tabs in the top tab bar and the vertical-tabs sidebar. There is no visual or structural separation between, say, three repositories' worth of work. Switching mental context between projects requires scanning a flat list, and tabs from unrelated projects compete for attention.

## Goals

- Group tabs by user-defined **project**.
- Make the active project glanceable and switching cheap.
- Preserve per-project work across switches: terminals stay running, scrollback intact.
- Reuse existing Warp primitives (toasts, vertical tabs, the `projects` recent-history table) rather than building parallel systems.

## Non-Goals (v1)

- Sharing the same project across two windows simultaneously (Slack-style, with mirrored panes).
- Drag-and-drop of tabs between projects in the rail.
- Per-project shells, env vars, AI profiles, settings.
- Auto-creating projects on first `cd` to a git root.
- Cross-machine sync of rail pin metadata.
- Rail status badges (unread, active process indicators).

## Concept

A **Project** is a user-pinned, named container for tabs (and, transitively, the panes inside them).

- Identified by an absolute filesystem path (its **primary directory**).
- Has user-editable **name**, **color**, and **glyph** (letter or emoji).
- Tabs belong to exactly one project at a time. The default project is the implicit **Inbox** (represented by `tabs.project_path IS NULL`).
- Active project is **per-window**: each Warp window has its own active project. Multiple windows can show different projects; the same project may also be active in multiple windows, in which case each window owns its own (separate) set of tabs labelled with that project.

## UI Components

### 1. Project Rail (new)

A 42 px column hugging the left edge of the window, *outside* the existing left panel. Always visible.

- Top to bottom: **Inbox** (fixed at top, non-removable), then user-pinned projects in `rail_position` order, then a `+` button to pin a new project.
- Each rail item: a 28×28 rounded-square icon tinted with the project color, centered glyph (letter or emoji). Active project: full opacity + leading accent bar. Others: ~60% opacity; hover bumps to 100%.
- **Tooltip** on hover: full name + tab count.
- **Click**: switches the window's active project.
- **Right-click context menu**: Rename, Change color, Change glyph, Set primary directory, Move up/down, Unpin (disabled for Inbox).
- **Drag** to reorder.

### 2. Left Panel Header (modified)

The vertical-tabs panel header gains a small project name + color dot indicating which project's tabs are listed below. The tab list itself filters by the active project (tabs whose `project_path` matches the window's `active_project_path`).

### 3. Cwd-Change Toast (new, uses existing `ToastStack` / `DismissibleToast`)

When a pane's cwd changes to a path inside a different pinned project's primary directory:

- Push a `DismissibleToast::default(...)` via `ToastStack::add_ephemeral_toast(toast, window_id, ctx)`.
- Body text: *"This tab moved to `/repos/client-x` — move to project **client-x**?"*
- `ActionButton`: **Move** → dispatches `WorkspaceAction::MoveTabToProject { tab_id, project_path }`.
- `ToastLink`: **Don't suggest for this tab** → dispatches `WorkspaceAction::SuppressMoveSuggestion { tab_id }`.
- Default dismiss button (existing toast affordance).
- Debounced: at most one suggestion per `(tab_id, target_project_path)` pair per session.

### 4. Top Tab Bar (modified behavior, no UI change)

When a project is active, the top tab bar shows only tabs whose `project_path` equals the window's `active_project_path`. The active tab pointer (`windows.active_tab_index`) is repointed on switch to the project's last-focused tab.

### 5. What does *not* change when switching projects

- The left panel's mode (Vertical Tabs vs. Warp Drive vs. File Tree vs. AI panels). These are global tools.
  - **Exception:** the file tree, when in tabs mode, follows the active project's primary directory. (No new state — it already takes a root path argument; the rail just feeds the active project's path.)
- Window chrome, settings, command palette, AI assistant.

## Data Model

Extend the existing `projects` table with rail metadata. The table currently stores a passive *history* of folders the user has opened (driven by `ProjectManagementModel` in `app/src/projects.rs`; consumed by the Welcome view, the recent-projects search palette, and AI project-rules / codebase-indexing flows). A pinned rail entry is a strict superset of a history entry: pinning a path that has no history row creates one (with `added_ts = last_opened_ts = now`); pinning a path that's already in history adds rail metadata to the existing row.

```sql
ALTER TABLE projects ADD COLUMN name          TEXT;     -- NULL = unpinned (history-only)
ALTER TABLE projects ADD COLUMN color         TEXT;     -- ProjectColor enum, serialized
ALTER TABLE projects ADD COLUMN glyph         TEXT;     -- single grapheme cluster (letter or emoji)
ALTER TABLE projects ADD COLUMN rail_position INTEGER;  -- ordering; non-NULL ⇔ pinned
CREATE UNIQUE INDEX projects_rail_position_idx ON projects (rail_position) WHERE rail_position IS NOT NULL;
```

**Pinned ⇔ `rail_position IS NOT NULL`.** When a row is pinned, the four new columns are all non-NULL. When unpinned, all four are NULL but the row stays for history. Existing rows (from before the migration) start with all four NULL and continue to function as history-only entries.

Add per-tab project membership and per-window active project:

```sql
ALTER TABLE tabs    ADD COLUMN project_path        TEXT;  -- NULL = Inbox; references projects.path
ALTER TABLE windows ADD COLUMN active_project_path TEXT;  -- NULL = Inbox; references projects.path
```

Tabs and windows reference `projects.path` directly (the existing PK). SQLite FK constraints aren't used by this codebase, so referential integrity is enforced at the application layer.

These ship as separate dated migration directories under `crates/persistence/migrations/`, following the existing convention (one directory per migration, `up.sql`, `down.sql`).

### Avoiding clobbering: split the persistence writer

The existing `save_project` in `app/src/persistence/sqlite.rs:1488` uses `.do_update().set(&project)` — i.e., it writes every column of `Project` on conflict. With the new columns, that would clobber rail metadata when called from the history path (e.g., the Welcome view re-opens a folder). To prevent this, split the writer:

- `save_project_history(conn, path, added_ts, last_opened_ts)` — used by `ProjectManagementModel`. UPSERT on `path`; on conflict, updates only `added_ts` and `last_opened_ts`.
- `save_project_rail(conn, path, name, color, glyph, rail_position)` — used by `RailProjectsModel`. UPSERT on `path`; on conflict, updates only the four rail columns. If no row exists for `path`, also inserts `added_ts = last_opened_ts = now`.
- `clear_project_rail(conn, path)` — used on unpin. UPDATE: sets the four rail columns to NULL on the existing row; never deletes.

Each writer touches a disjoint column subset, so the two models cannot race-clobber each other regardless of in-memory load order. The `Project` Diesel struct gains optional rail fields (`Option<String>`, `Option<i32>`) so reads return them naturally.

`delete_project` and `ModelEvent::DeleteProject` (currently dead code with no emitters) are left in place untouched. We do not introduce any new caller for them in v1.

### In-memory model

A new singleton `RailProjectsModel` (sibling of `ProjectManagementModel`):

- On startup, loads only rows where `rail_position IS NOT NULL`, keyed by `path`.
- Exposes `pinned_projects() -> Vec<RailProject>` ordered by `rail_position`.
- Exposes mutation APIs: `pin`, `unpin`, `rename`, `recolor`, `reglyph`, `reorder`. Each persists via the column-scoped writers (`ModelEvent::SaveProjectRail { path, name, color, glyph, rail_position }` / `ModelEvent::ClearProjectRail { path }`) and emits a `RailProjectEvent` for view subscribers.
- Pinning a path the user has never opened just creates a fresh history+rail row in one shot via `save_project_rail` (which fills in `added_ts = last_opened_ts = now` when no row exists).
- May subscribe to `ProjectManagementModel` events to offer a "Pin to rail" affordance from recent-projects entries.

`ProjectManagementModel` is left mostly unchanged: its existing in-memory `HashMap<PathBuf, Project>` continues to work, but it now switches to calling `save_project_history` (the new column-scoped writer) instead of `save_project`. Loading still reads every row; it just ignores the rail columns. The two models coexist on the same rows but write disjoint column sets.

### Per-project last-active tab

To restore the right tab when switching projects, the workspace keeps a per-window-per-project last-active map:

```rust
HashMap<(WindowId, Option<ProjectPath>), TabId>
```

In-memory only. On startup, seeded only for the *currently active* project of each window (since persistence stores one active tab per window, not per project). Other (window, project) pairs fall back to "first tab in project, by `tabs.id`" until a tab in that project is focused once and the entry is populated.

## Actions and Flows

New `WorkspaceAction` variants:

- `SwitchActiveProject { project_path: Option<String> }` — `None` = Inbox.
- `PinProject { path: String, name: String, color: ProjectColor, glyph: ProjectGlyph }`
- `UnpinProject { path: String }`
- `RenameProject { path: String, new_name: String }`
- `RecolorProject { path: String, color: ProjectColor }`
- `SetProjectGlyph { path: String, glyph: ProjectGlyph }`
- `ReorderProject { path: String, new_position: i32 }`
- `MoveTabToProject { tab_id: TabId, project_path: Option<String> }`
- `SuppressMoveSuggestion { tab_id: TabId }`

### Switch flow

1. User clicks a rail icon (or hits the `Cmd+Ctrl+N` chord registered for that rail position).
2. `WorkspaceAction::SwitchActiveProject { project_path }` dispatched.
3. Workspace persists `windows.active_project_path = project_path`.
4. Top tab bar re-renders, filtering to tabs where `tab.project_path == project_path`.
5. Workspace activates the project's last-focused tab (via the in-memory map; falls back to first tab in the project; falls back to creating an empty welcome state).
6. Vertical tabs follow the active tab's panes via existing wiring.
7. Background processes in the previously-active project's tabs continue running untouched.

### Tab → project assignment

- New tab created via the rail's *"+ tab in this project"* affordance: assigned to the active project; default cwd = project's primary directory.
- New tab created via the top-bar `+`: matched against pinned projects by longest primary-directory prefix; falls back to active project; falls back to Inbox.
- `cd` in a pane changes the pane's cwd. If the pane's cwd is inside a *different* pinned project's primary directory (longest prefix), and the tab is not already in that project, push the cwd-change toast (above). The tab is **not** moved automatically.

### Unpinning a project

"Unpin" is the only rail-level remove action in v1. There is **no separate "delete project" affordance**, because the `projects` table is shared infrastructure used by other features (Welcome view, recent-projects palette, AI flows). Removing rows there is out of scope and not needed.

When the user unpins a project from the rail:

- Set `name = color = glyph = rail_position = NULL` on the `projects` row via `clear_project_rail(path)`. The history columns (`added_ts`, `last_opened_ts`) are preserved.
- Tabs keep their `project_path`. They become invisible in any rail (no rail entry exists for that path in `RailProjectsModel`'s view), effectively appearing as Inbox tabs in the UI. Re-pinning the same path later restores prior membership: every tab whose `project_path` equals that path naturally re-aggregates under the rail entry.
- The folder remains in the recent-projects palette and Welcome view.
- A confirmation prompt appears before unpinning if the project has any tabs in any window: *"Unpin **client-x**? N tab(s) will move to Inbox (re-pinning will restore them)."*

### Edge cases

- **Pinning a path that's already pinned:** no-op; transient toast points to the existing rail entry.
- **Primary directory no longer exists on disk:** rail entry still works (it's a label). Creating a new tab from that rail entry warns and falls back to `$HOME`.
- **Two pinned projects with overlapping primary dirs (e.g. monorepo and a subfolder):** longest path prefix wins. Ties broken by ascending `rail_position`.
- **Inbox:** non-deletable, non-renamable, fixed color/glyph, fixed top position.
- **Closing the last window:** projects (rail entries) persist; per-window active state is per-window so this is fine.

## Keybindings

Registered as `EditableBinding`s under group `bindings::BindingGroup::Navigation` so users can rebind:

- `workspace:activate_first_project` … `workspace:activate_ninth_project` → `WorkspaceAction::SwitchActiveProject` to rail position 1..9. Default chord: `cmdorctrl-ctrl-1` … `cmdorctrl-ctrl-9`. Rationale: `Cmd+1..9` is already bound to `ActivateTabByNumber`; `Cmd+Shift+1..9` overlaps macOS screenshot shortcuts (`Cmd+Shift+3/4/5`); `Cmd+Ctrl+1..9` is free in this codebase and only the lone `Cmd+Ctrl+T` shares the `Cmd+Ctrl` namespace (different keys, no conflict).
- `workspace:activate_inbox` → `Cmd+Ctrl+0` (Inbox).
- `workspace:next_project` / `workspace:prev_project` → provisional default `Cmd+Ctrl+Tab` / `Cmd+Ctrl+Shift+Tab`; finalize during implementation by checking conflicts in `app/src/workspace/mod.rs` keystroke registrations.
- `workspace:create_project` — no default chord; available via the command palette.

## Telemetry

A new `RailTelemetryEvent` enum (mirroring `VerticalTabsTelemetryEvent` shape, defined in `app/src/workspace/view/vertical_tabs/telemetry.rs`):

- `project_pinned`
- `project_unpinned`
- `project_renamed`
- `project_recolored`
- `project_reordered`
- `project_switched { from: Option<String>, to: Option<String>, source: Click | Keystroke | Suggestion }`
- `move_suggestion_shown { tab_id, target_project_path }`
- `move_suggestion_accepted`
- `move_suggestion_dismissed`
- `tab_assigned_to_project { source: Manual | NewTabAutoMatch | RailNewTab }`

## Error Handling

- Pin/unpin/reorder DB write failures: log via existing logger, revert in-memory state, surface a `DismissibleToast::error` to the workspace. Same pattern as `ProjectManagementModel::save_project` today (model-event channel; on send error, log and continue).
- Migration on existing installs: the four new columns on `projects` and the two new columns on `tabs`/`windows` are all nullable, default NULL. Existing rows in `projects` become history-only (no rail metadata); existing tabs become Inbox tabs (`project_path IS NULL`). No data loss; no user-visible change until the user pins their first project.

## Testing

- **Unit tests** for `RailProjectsModel`: pin/unpin lifecycle, `rail_position` ordering, longest-prefix path matcher.
- **Workspace view tests** (existing `app/src/workspace/view_test.rs` patterns) for `SwitchActiveProject`: tab visibility filter, last-active-tab restoration on switch, persistence round-trip.
- **Vertical-tabs tests** (`app/src/workspace/view/vertical_tabs_tests.rs`) extended with the project filter predicate.
- **Persistence tests**: existing diesel migration test harness; verify the migrations are idempotent, that history reads/writes via `ProjectManagementModel` continue to work as before, that pinning preserves history columns, that unpinning preserves history columns and only nulls the rail columns, and that `save_project_history` and `save_project_rail` cannot clobber each other's columns.
- **Integration test** in `crates/integration` (per `warp-integration-test` skill conventions): pin two projects, open tabs in each, switch via rail click, assert top tab bar and vertical tabs reflect only the active project; trigger `cd` and assert the toast appears, click Move, assert the tab moves.

## Relationship to AI Code Workspace

Warp already has a "code workspace" concept in `crates/ai/src/workspace.rs` (`PersistedWorkspace`) that defines the scope for codebase indexing, project rules, and LSP. It is keyed by repo path, the same identifier the rail uses for a pinned project. The two are deliberately kept independent in v1:

- **Shared join key, independent lifecycle.** A rail project's `path` may equal an AI workspace's `repo_path`, but pinning/unpinning a rail project does not create, modify, or delete an AI workspace — and vice versa. Each model owns its own table (`projects` for rail/history, `workspace_metadata` for AI scope) and its own writers.
- **Different gates.** The rail is fully local-first: no cloud calls, no account dependency, no AI feature flags. The AI workspace requires a Warp account and AI to be enabled (`UserWorkspaces::is_codebase_context_enabled`). A logged-out user's rail works fully; their AI workspace is dormant.
- **No surfaced AI affordances on rail UI.** The rail's right-click menu, tooltips, and pin dialog do not mention or imply AI features. Codebase indexing and project rules continue to live in their existing surfaces (Settings → AI, Welcome view, etc.).
- **Naming.** "Project" is the user-facing word for a rail entry. "Code workspace" remains the term for the AI scope. They overlap on `path` but not on identity in the UI.

Convergence is plausible long-term — a single "project" entity with rail/history/code faces — but is explicitly out of scope for v1. Doing it now would couple rail's lifecycle to a feature behind login and an evolving server-side gate. Keeping them independent preserves the rail as a useful, fully-local feature even when AI is unavailable.

## Component / Module Layout

New code lands in:

- `app/src/workspace/rail/` — new module
  - `mod.rs` — `RailProjectsModel` (singleton)
  - `view.rs` — rail rendering + drag/context menu
  - `telemetry.rs` — `RailTelemetryEvent`
  - `tests.rs`

Modified code:

- `crates/persistence/migrations/<date>_add_rail_columns_to_projects/`
- `crates/persistence/migrations/<date>_add_project_path_to_tabs/`
- `crates/persistence/migrations/<date>_add_active_project_path_to_windows/`
- `crates/persistence/src/schema.rs` — regenerated.
- `crates/persistence/src/model.rs` — extend `Project` struct with optional `name`, `color`, `glyph`, `rail_position` fields.
- `app/src/persistence/sqlite.rs` — split `save_project` into `save_project_history` and `save_project_rail`; add `clear_project_rail`. Add new `ModelEvent` variants `SaveProjectHistory`, `SaveProjectRail`, `ClearProjectRail`. Leave existing `save_project` / `delete_project` / their `ModelEvent`s in place untouched.
- `app/src/projects.rs` — `ProjectManagementModel` switches its writer to emit `ModelEvent::SaveProjectHistory` (column-scoped) instead of `UpsertProject`.
- `app/src/workspace/action.rs` — new `WorkspaceAction` variants.
- `app/src/workspace/mod.rs` — register new `EditableBinding`s.
- `app/src/workspace/view.rs` — handle new actions; integrate rail view.
- `app/src/workspace/view/vertical_tabs.rs` — add project filter to tab/pane summaries; render header project name+color.
- `app/src/workspace/toast_stack.rs` — no API change; add new toast factory in workspace view.
- `app/src/workspace/view/left_panel.rs` — accept rail width; nudge file-tree root to active project's primary dir.

## Open Questions

None blocking implementation. Kept as future considerations:

- Should rail items show an unread/activity badge (e.g., a recent terminal print, a finished long-running command) when their project is not active? Consider for v2.
- Should the rail sync across machines via the existing settings sync? V2.
- Should pinning be promotable from the recent-projects palette (a "Pin to rail" button)? Likely yes; cheap to add.
