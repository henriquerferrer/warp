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
- Tabs belong to exactly one project at a time. The default project is the implicit **Inbox** (no row, represented by `tabs.project_pin_id IS NULL`).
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

The vertical-tabs panel header gains a small project name + color dot indicating which project's tabs are listed below. The tab list itself filters by the active project (tabs whose `project_pin_id` matches the window's `active_project_pin_id`).

### 3. Cwd-Change Toast (new, uses existing `ToastStack` / `DismissibleToast`)

When a pane's cwd changes to a path inside a different pinned project's primary directory:

- Push a `DismissibleToast::default(...)` via `ToastStack::add_ephemeral_toast(toast, window_id, ctx)`.
- Body text: *"This tab moved to `/repos/client-x` — move to project **client-x**?"*
- `ActionButton`: **Move** → dispatches `WorkspaceAction::MoveTabToProject { tab_id, pin_id }`.
- `ToastLink`: **Don't suggest for this tab** → dispatches `WorkspaceAction::SuppressMoveSuggestion { tab_id }`.
- Default dismiss button (existing toast affordance).
- Debounced: at most one suggestion per `(tab_id, target_pin_id)` pair per session.

### 4. Top Tab Bar (modified behavior, no UI change)

When a project is active, the top tab bar shows only tabs whose `project_pin_id` equals the window's `active_project_pin_id`. The active tab pointer (`windows.active_tab_index`) is repointed on switch to the project's last-focused tab.

### 5. What does *not* change when switching projects

- The left panel's mode (Vertical Tabs vs. Warp Drive vs. File Tree vs. AI panels). These are global tools.
  - **Exception:** the file tree, when in tabs mode, follows the active project's primary directory. (No new state — it already takes a root path argument; the rail just feeds the active project's path.)
- Window chrome, settings, command palette, AI assistant.

## Data Model

The existing `projects` table is left untouched. It already serves as a passive *history* of folders the user has opened (used by the Welcome view's "Open existing project," the recent-projects search palette, and AI project-rules / codebase-indexing flows). The rail feature is curated and orthogonal to that history, so it gets its own table.

Add a new `project_pins` table:

```sql
CREATE TABLE project_pins (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    path          TEXT    NOT NULL UNIQUE,         -- absolute primary directory
    name          TEXT    NOT NULL,                -- rail label
    color         TEXT    NOT NULL,                -- ProjectColor enum, serialized
    glyph         TEXT    NOT NULL,                -- single grapheme cluster (letter or emoji)
    rail_position INTEGER NOT NULL                  -- ordering; unique per row
);
CREATE UNIQUE INDEX project_pins_rail_position_idx ON project_pins (rail_position);
```

Pin and history are independent: pinning a path *does not* require a row in `projects`, and unpinning does not affect `projects`. They may coexist for the same path or not.

Add per-tab project membership:

```sql
ALTER TABLE tabs ADD COLUMN project_pin_id INTEGER;   -- NULL = Inbox; FK-by-value to project_pins.id
```

Add per-window active project:

```sql
ALTER TABLE windows ADD COLUMN active_project_pin_id INTEGER; -- NULL = Inbox
```

These ship as separate dated migration directories under `crates/persistence/migrations/`, following the existing convention (one directory per migration, `up.sql`, `down.sql`). SQLite does not enforce FK constraints by default in this codebase, so referential integrity is enforced at the application layer (when a pin is deleted, tabs and windows pointing to it are nulled out — see Unpinning below).

### In-memory model

A new singleton `RailProjectsModel` (sibling of `ProjectManagementModel`):

- Loads `project_pins` rows on startup, keyed by `id`.
- Exposes `pinned_projects() -> Vec<RailProject>` ordered by `rail_position`.
- Exposes mutation APIs: `pin`, `unpin`, `rename`, `recolor`, `reglyph`, `reorder`, `set_primary_dir`. Each persists via a new `ModelEvent::UpsertProjectPin { pin }` / `ModelEvent::DeleteProjectPin { id }` and emits a `RailProjectEvent`.
- Optionally subscribes to `ProjectManagementModel` events so the rail can offer a "Pin to rail" affordance from recent-projects entries (cheap; no functional dependency).

`ProjectManagementModel` is untouched; the two models coexist independently.

### Per-project last-active tab

To restore the right tab when switching projects, the workspace keeps a per-window-per-project last-active map:

```rust
HashMap<(WindowId, Option<ProjectPinId>), TabId>
```

In-memory only. On startup, seeded only for the *currently active* project of each window (since persistence stores one active tab per window, not per project). Other (window, project) pairs fall back to "first tab in project, by `tabs.id`" until a tab in that project is focused once and the entry is populated.

## Actions and Flows

New `WorkspaceAction` variants:

- `SwitchActiveProject { pin_id: Option<ProjectPinId> }` — `None` = Inbox.
- `PinProject { path: String, name: String, color: ProjectColor, glyph: ProjectGlyph }`
- `UnpinProject { pin_id: ProjectPinId }`
- `RenameProject { pin_id: ProjectPinId, new_name: String }`
- `RecolorProject { pin_id: ProjectPinId, color: ProjectColor }`
- `SetProjectGlyph { pin_id: ProjectPinId, glyph: ProjectGlyph }`
- `ReorderProject { pin_id: ProjectPinId, new_position: i32 }`
- `MoveTabToProject { tab_id: TabId, pin_id: Option<ProjectPinId> }`
- `SuppressMoveSuggestion { tab_id: TabId }`

### Switch flow

1. User clicks a rail icon (or hits the `Cmd+Ctrl+N` chord registered for that rail position).
2. `WorkspaceAction::SwitchActiveProject { pin_id }` dispatched.
3. Workspace persists `windows.active_project_pin_id = pin_id`.
4. Top tab bar re-renders, filtering to tabs where `tab.project_pin_id == pin_id`.
5. Workspace activates the project's last-focused tab (via the in-memory map; falls back to first tab in the project; falls back to creating an empty welcome state).
6. Vertical tabs follow the active tab's panes via existing wiring.
7. Background processes in the previously-active project's tabs continue running untouched.

### Tab → project assignment

- New tab created via the rail's *"+ tab in this project"* affordance: assigned to the active project; default cwd = project's primary directory.
- New tab created via the top-bar `+`: matched against pinned projects by longest primary-directory prefix; falls back to active project; falls back to Inbox.
- `cd` in a pane changes the pane's cwd. If the pane's cwd is inside a *different* pinned project's primary directory (longest prefix), and the tab is not already in that project, push the cwd-change toast (above). The tab is **not** moved automatically.

### Unpinning a project

"Unpin" is the only rail-level remove action in v1. There is **no separate "delete project" affordance**, because the path-based `projects` history is shared infrastructure used by other features (Welcome view, recent-projects palette, AI flows). Removing rows there is out of scope.

When the user unpins a project from the rail:

- Delete the row from `project_pins` (cascading at the application layer: any `tabs.project_pin_id` and `windows.active_project_pin_id` referencing this id are set to NULL).
- The corresponding `projects` row (the path-history entry, if one exists) is **not** touched. The folder still appears in the recent-projects palette and continues to be usable elsewhere.
- Affected tabs become Inbox tabs immediately. (Re-pinning the same path later does *not* restore prior membership; tabs would have to be moved back manually. This is a deliberate v1 simplification — the alternative requires a "tombstone" mechanism that's complexity we don't need yet.)
- A confirmation prompt appears before unpinning if the project has any tabs in any window: *"Unpin **client-x**? N tab(s) will move to Inbox."*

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
- `project_switched { from: Option<ProjectPinId>, to: Option<ProjectPinId>, source: Click | Keystroke | Suggestion }`
- `move_suggestion_shown { tab_id, target_pin_id }`
- `move_suggestion_accepted`
- `move_suggestion_dismissed`
- `tab_assigned_to_project { source: Manual | NewTabAutoMatch | RailNewTab }`

## Error Handling

- Pin/unpin/reorder DB write failures: log via existing logger, revert in-memory state, surface a `DismissibleToast::error` to the workspace. Same pattern as `ProjectManagementModel::save_project` today (model-event channel; on send error, log and continue).
- Migration on existing installs: the new `project_pins` table starts empty; new columns on `tabs` and `windows` are nullable, default NULL. Existing tabs become Inbox tabs (`project_pin_id IS NULL`). No data loss; no user-visible change until the user pins their first project.

## Testing

- **Unit tests** for `RailProjectsModel`: pin/unpin lifecycle, `rail_position` ordering, longest-prefix path matcher.
- **Workspace view tests** (existing `app/src/workspace/view_test.rs` patterns) for `SwitchActiveProject`: tab visibility filter, last-active-tab restoration on switch, persistence round-trip.
- **Vertical-tabs tests** (`app/src/workspace/view/vertical_tabs_tests.rs`) extended with the project filter predicate.
- **Persistence tests**: existing diesel migration test harness; verify the migrations are idempotent, that the existing `projects` table is untouched, and that unpinning a project nulls out referencing `tabs.project_pin_id` and `windows.active_project_pin_id`.
- **Integration test** in `crates/integration` (per `warp-integration-test` skill conventions): pin two projects, open tabs in each, switch via rail click, assert top tab bar and vertical tabs reflect only the active project; trigger `cd` and assert the toast appears, click Move, assert the tab moves.

## Component / Module Layout

New code lands in:

- `app/src/workspace/rail/` — new module
  - `mod.rs` — `RailProjectsModel` (singleton)
  - `view.rs` — rail rendering + drag/context menu
  - `telemetry.rs` — `RailTelemetryEvent`
  - `tests.rs`

Modified code:

- `crates/persistence/migrations/<date>_create_project_pins/`
- `crates/persistence/migrations/<date>_add_project_pin_id_to_tabs/`
- `crates/persistence/migrations/<date>_add_active_project_pin_id_to_windows/`
- `crates/persistence/src/schema.rs` — regenerated.
- `crates/persistence/src/model.rs` — add `ProjectPin` and `NewProjectPin` structs.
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
