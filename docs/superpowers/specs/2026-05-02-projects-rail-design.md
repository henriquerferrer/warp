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
- Tabs belong to exactly one project at a time. The default project is the implicit **Inbox** (no row, represented by `project_path IS NULL`).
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

The vertical-tabs panel header gains a small project name + color dot indicating which project's tabs are listed below. The tab list itself already filters via the active project (tabs whose `project_path` matches the active project's path).

### 3. Cwd-Change Toast (new, uses existing `ToastStack` / `DismissibleToast`)

When a pane's cwd changes to a path inside a different pinned project's primary directory:

- Push a `DismissibleToast::default(...)` via `ToastStack::add_ephemeral_toast(toast, window_id, ctx)`.
- Body text: *"This tab moved to `/repos/client-x` — move to project **client-x**?"*
- `ActionButton`: **Move** → dispatches `WorkspaceAction::MoveTabToProject { tab_id, project_path }`.
- `ToastLink`: **Don't suggest for this tab** → dispatches `WorkspaceAction::SuppressMoveSuggestion { tab_id }`.
- Default dismiss button (existing toast affordance).
- Debounced: at most one suggestion per `(tab_id, target_project_path)` pair per session.

### 4. Top Tab Bar (modified behavior, no UI change)

When a project is active, the top tab bar shows only tabs whose `project_path` equals the active project's path. The active tab pointer (`windows.active_tab_index`) is repointed on switch to the project's last-focused tab.

### 5. What does *not* change when switching projects

- The left panel's mode (Vertical Tabs vs. Warp Drive vs. File Tree vs. AI panels). These are global tools.
  - **Exception:** the file tree, when in tabs mode, follows the active project's primary directory. (No new state — it already takes a root path argument; the rail just feeds the active project's path.)
- Window chrome, settings, command palette, AI assistant.

## Data Model

Extend the existing `projects` table (already used by recent-projects history, project rules, codebase indexing):

```sql
ALTER TABLE projects ADD COLUMN name TEXT;            -- NULL = unpinned (history-only)
ALTER TABLE projects ADD COLUMN color TEXT;           -- ProjectColor enum, serialized
ALTER TABLE projects ADD COLUMN glyph TEXT;           -- single grapheme cluster
ALTER TABLE projects ADD COLUMN rail_position INTEGER; -- non-NULL ⇔ pinned to rail
```

Pinning rule: a `projects` row is **pinned** (rail-visible) iff `rail_position IS NOT NULL`. The other columns are non-NULL when pinned, NULL when not. Existing rows are unaffected (they remain history-only).

Add per-tab project membership:

```sql
ALTER TABLE tabs ADD COLUMN project_path TEXT;        -- NULL = Inbox; otherwise FK-by-value to projects.path
```

Add per-window active project:

```sql
ALTER TABLE windows ADD COLUMN active_project_path TEXT; -- NULL = Inbox
```

These are added as separate dated migration directories under `crates/persistence/migrations/`, following the existing convention (one directory per migration, `up.sql`, `down.sql`).

### In-memory model

A new singleton `RailProjectsModel` (sibling of `ProjectManagementModel`):

- Loads pinned `Project` rows on startup, keyed by `path`.
- Exposes `pinned_projects() -> Vec<RailProject>` ordered by `rail_position`.
- Exposes mutation APIs: `pin`, `unpin`, `rename`, `recolor`, `reglyph`, `reorder`, `set_primary_dir`. Each persists via `ModelEvent::UpsertProject` (existing) and emits a `RailProjectEvent`.
- Subscribes to `ProjectManagementModel` events so promotion of a history entry to a pinned project is a single transition.

The existing `ProjectManagementModel` is unchanged; it continues to be the source of truth for the path-based history. `RailProjectsModel` is a thin filtered view over the same underlying rows.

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

1. User clicks a rail icon (or hits the `Cmd+Shift+N` chord registered for that rail position).
2. `WorkspaceAction::SwitchActiveProject { project_path }` dispatched.
3. Workspace persists `windows.active_project_path = project_path`.
4. Top tab bar re-renders, filtering to tabs where `tab.project_path == project_path`.
5. Workspace activates the project's last-focused tab (via the in-memory map; falls back to first tab in the project; falls back to creating an empty welcome state).
6. Vertical tabs follow the active tab's panes via existing wiring.
7. Background processes in the previously-active project's tabs continue running untouched.

### Tab → project assignment

- New tab created via the rail's *"+ tab in this project"* affordance: assigned to the active project; default cwd = project's primary directory.
- New tab created via the top-bar `+`: matched against pinned projects by longest primary-directory prefix; falls back to active project; falls back to Inbox.
- `cd` in a pane changes the pane's cwd. If the pane's cwd matches a *different* pinned project's primary directory (longest prefix), and the tab is not already in that project, push the cwd-change toast (above). The tab is **not** moved automatically.

### Unpinning a project

When the user unpins a project from the rail:

- Set `name = color = glyph = rail_position = NULL` on the `projects` row (it remains as recent-history).
- Tabs keep their `project_path`. They become invisible in any rail (no rail entry exists for that path), effectively appearing as Inbox tabs in the UI. Re-pinning the same path restores them to that project's grouping.
- *Rationale:* preserves the user's grouping work in case unpinning was accidental or temporary.

### Edge cases

- **Pinning a path that's already pinned:** no-op; transient toast points to the existing rail entry.
- **Primary directory no longer exists on disk:** rail entry still works (it's a label). Creating a new tab from that rail entry warns and falls back to `$HOME`.
- **Two pinned projects with overlapping primary dirs (e.g. monorepo and a subfolder):** longest path prefix wins. Ties broken by ascending `rail_position`.
- **Inbox:** non-deletable, non-renamable, fixed color/glyph, fixed top position.
- **Closing the last window:** projects (rail entries) persist; per-window active state is per-window so this is fine.

## Keybindings

Registered as `EditableBinding`s under group `bindings::BindingGroup::Navigation` so users can rebind:

- `workspace:activate_first_project` … `workspace:activate_ninth_project` → `WorkspaceAction::SwitchActiveProject` to rail position 1..9. Default chord: `cmdorctrl-shift-1` … `cmdorctrl-shift-9`. (Avoiding `Cmd+Ctrl-N` because `Cmd+Ctrl-T` is already taken by tab configs and we want a single namespace; avoiding `Cmd+N` because `Cmd+1..9` already maps to tab activation.)
- `workspace:activate_inbox` → `Cmd+Shift+0` (Inbox).
- `workspace:next_project` / `workspace:prev_project` → provisional default `Cmd+Ctrl+Tab` / `Cmd+Ctrl+Shift+Tab`; finalize during implementation by checking conflicts in `app/src/workspace/mod.rs` keystroke registrations.
- `workspace:create_project` — no default chord; available via the command palette.

## Telemetry

A new `RailTelemetryEvent` enum (mirroring `VerticalTabsTelemetryEvent` shape, defined in `app/src/workspace/view/vertical_tabs/telemetry.rs`):

- `project_pinned`
- `project_unpinned`
- `project_renamed`
- `project_recolored`
- `project_reordered`
- `project_switched { from: Option<path>, to: Option<path>, source: Click | Keystroke | Suggestion }`
- `move_suggestion_shown { tab_id, target_project_path }`
- `move_suggestion_accepted`
- `move_suggestion_dismissed`
- `tab_assigned_to_project { source: Manual | NewTabAutoMatch | RailNewTab }`

## Error Handling

- Pin/unpin/reorder DB write failures: log via existing logger, revert in-memory state, surface a `DismissibleToast::error` to the workspace. Same pattern as `ProjectManagementModel::save_project` today (model-event channel; on send error, log and continue).
- Migration on existing installs: all new columns are nullable, default NULL. Existing tabs become Inbox tabs (`project_path IS NULL`). No data loss; no user-visible change until the user pins their first project.

## Testing

- **Unit tests** for `RailProjectsModel`: pin/unpin lifecycle, `rail_position` ordering, longest-prefix path matcher.
- **Workspace view tests** (existing `app/src/workspace/view_test.rs` patterns) for `SwitchActiveProject`: tab visibility filter, last-active-tab restoration on switch, persistence round-trip.
- **Vertical-tabs tests** (`app/src/workspace/view/vertical_tabs_tests.rs`) extended with the project filter predicate.
- **Persistence tests**: existing diesel migration test harness; verify the migration is idempotent and that rows in pre-existing `projects` rows continue to be read/written as before.
- **Integration test** in `crates/integration` (per `warp-integration-test` skill conventions): pin two projects, open tabs in each, switch via rail click, assert top tab bar and vertical tabs reflect only the active project; trigger `cd` and assert the toast appears, click Move, assert the tab moves.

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
- `crates/persistence/src/model.rs` — extend `Project` struct.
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
