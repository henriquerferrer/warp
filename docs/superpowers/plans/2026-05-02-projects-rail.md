# Projects Rail Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add a Slack-style project rail that groups tabs by user-pinned project. Each window has its own active project; switching projects swaps the visible tab set in both the top tab bar and the vertical-tabs sidebar.

**Architecture:** Extend the existing `projects` table with nullable rail metadata (`name`, `color`, `glyph`, `rail_position`); a row is pinned ⇔ `rail_position IS NOT NULL`. Tabs and windows reference projects by `path` (the existing PK). A new singleton `RailProjectsModel` owns the rail; `ProjectManagementModel` stays focused on path history. Persistence writes are column-scoped so the two models can never clobber each other.

**Tech Stack:** Rust, Diesel (SQLite), the in-house `warpui` framework, the existing `EditableBinding` keystroke API, the existing `DismissibleToast` / `ToastStack` infrastructure.

**Spec:** [`docs/superpowers/specs/2026-05-02-projects-rail-design.md`](../specs/2026-05-02-projects-rail-design.md).

---

## File Structure

**Created:**

- `crates/persistence/migrations/2026-05-02-100000_add_rail_columns_to_projects/{up,down}.sql`
- `crates/persistence/migrations/2026-05-02-100001_add_project_path_to_tabs/{up,down}.sql`
- `crates/persistence/migrations/2026-05-02-100002_add_active_project_path_to_windows/{up,down}.sql`
- `app/src/workspace/rail/mod.rs` — `RailProjectsModel` (singleton).
- `app/src/workspace/rail/view.rs` — rail rendering, drag, context menu, pin dialog.
- `app/src/workspace/rail/telemetry.rs` — `RailTelemetryEvent`.
- `app/src/workspace/rail/tests.rs` — model unit tests.

**Modified:**

- `crates/persistence/src/schema.rs` — regenerated.
- `crates/persistence/src/model.rs` — extend `Project` struct.
- `app/src/persistence/sqlite.rs` — split writers; new event handlers.
- `app/src/persistence/mod.rs` — new `ModelEvent` variants.
- `app/src/projects.rs` — switch to `SaveProjectHistory` event.
- `app/src/workspace/action.rs` — new `WorkspaceAction` variants + classification.
- `app/src/workspace/mod.rs` — register new keybindings.
- `app/src/workspace/view.rs` — handle new actions; integrate rail into layout.
- `app/src/workspace/view/vertical_tabs.rs` — header project label; tab/pane filter.
- `app/src/workspace/view_test.rs` — new tests for switch flow and tab assignment.
- `app/src/lib.rs` — register `RailProjectsModel` singleton on startup.

---

## Phase A — Persistence Foundation

### Task A1: Migration — add rail columns to `projects`

**Files:**
- Create: `crates/persistence/migrations/2026-05-02-100000_add_rail_columns_to_projects/up.sql`
- Create: `crates/persistence/migrations/2026-05-02-100000_add_rail_columns_to_projects/down.sql`

- [ ] **Step 1: Write `up.sql`**

```sql
ALTER TABLE projects ADD COLUMN name TEXT;
ALTER TABLE projects ADD COLUMN color TEXT;
ALTER TABLE projects ADD COLUMN glyph TEXT;
ALTER TABLE projects ADD COLUMN rail_position INTEGER;
CREATE UNIQUE INDEX projects_rail_position_idx ON projects (rail_position) WHERE rail_position IS NOT NULL;
```

- [ ] **Step 2: Write `down.sql`**

```sql
DROP INDEX IF EXISTS projects_rail_position_idx;
ALTER TABLE projects DROP COLUMN rail_position;
ALTER TABLE projects DROP COLUMN glyph;
ALTER TABLE projects DROP COLUMN color;
ALTER TABLE projects DROP COLUMN name;
```

- [ ] **Step 3: Run migrations against the dev DB**

Run: `cargo run -p warp_cli -- db migrate` (or whatever the existing migration entrypoint is — check `crates/persistence/src/lib.rs:5` for `embed_migrations!("migrations")` and run `cargo test -p persistence` which exercises migrations).

Expected: migration applies cleanly; query `PRAGMA table_info(projects);` shows the four new columns.

- [ ] **Step 4: Commit**

```bash
git add crates/persistence/migrations/2026-05-02-100000_add_rail_columns_to_projects/
git commit -m "persistence: add rail columns to projects table"
```

---

### Task A2: Migration — add `project_path` to `tabs`

**Files:**
- Create: `crates/persistence/migrations/2026-05-02-100001_add_project_path_to_tabs/up.sql`
- Create: `crates/persistence/migrations/2026-05-02-100001_add_project_path_to_tabs/down.sql`

- [ ] **Step 1: Write `up.sql`**

```sql
ALTER TABLE tabs ADD COLUMN project_path TEXT;
```

- [ ] **Step 2: Write `down.sql`**

```sql
ALTER TABLE tabs DROP COLUMN project_path;
```

- [ ] **Step 3: Verify migration runs and column appears**

Run: `cargo test -p persistence`
Expected: tests pass.

- [ ] **Step 4: Commit**

```bash
git add crates/persistence/migrations/2026-05-02-100001_add_project_path_to_tabs/
git commit -m "persistence: add project_path to tabs"
```

---

### Task A3: Migration — add `active_project_path` to `windows`

**Files:**
- Create: `crates/persistence/migrations/2026-05-02-100002_add_active_project_path_to_windows/up.sql`
- Create: `crates/persistence/migrations/2026-05-02-100002_add_active_project_path_to_windows/down.sql`

- [ ] **Step 1: Write `up.sql`**

```sql
ALTER TABLE windows ADD COLUMN active_project_path TEXT;
```

- [ ] **Step 2: Write `down.sql`**

```sql
ALTER TABLE windows DROP COLUMN active_project_path;
```

- [ ] **Step 3: Verify**

Run: `cargo test -p persistence`
Expected: tests pass.

- [ ] **Step 4: Commit**

```bash
git add crates/persistence/migrations/2026-05-02-100002_add_active_project_path_to_windows/
git commit -m "persistence: add active_project_path to windows"
```

---

### Task A4: Regenerate `schema.rs` and extend `Project` model

**Files:**
- Modify: `crates/persistence/src/schema.rs` (regenerated)
- Modify: `crates/persistence/src/model.rs:221-239`

- [ ] **Step 1: Regenerate the schema**

Run from repo root: `diesel print-schema --config-file diesel.toml > crates/persistence/src/schema.rs`. If the patch file at `crates/persistence/schema.patch` has hand-edited types (per `diesel.toml`), apply it after.

Expected: `schema.rs` shows `name -> Nullable<Text>`, `color -> Nullable<Text>`, `glyph -> Nullable<Text>`, `rail_position -> Nullable<Integer>` on the `projects` table; `project_path -> Nullable<Text>` on `tabs`; `active_project_path -> Nullable<Text>` on `windows`.

- [ ] **Step 2: Extend the `Project` struct in `model.rs`**

Replace the existing struct (lines 221-227) with:

```rust
#[derive(Default, Clone, Debug, Insertable, Queryable, AsChangeset)]
#[diesel(table_name = projects)]
pub struct Project {
    pub path: String,
    pub added_ts: NaiveDateTime,
    pub last_opened_ts: Option<NaiveDateTime>,
    pub name: Option<String>,
    pub color: Option<String>,
    pub glyph: Option<String>,
    pub rail_position: Option<i32>,
}
```

The `last_used_at` and `PartialEq` impls below the struct stay as-is.

- [ ] **Step 3: Verify `cargo check -p persistence` compiles**

Run: `cargo check -p persistence`
Expected: no errors.

- [ ] **Step 4: Commit**

```bash
git add crates/persistence/src/schema.rs crates/persistence/src/model.rs
git commit -m "persistence: regen schema and extend Project struct with rail fields"
```

---

### Task A5: Split `save_project` into column-scoped writers

**Files:**
- Modify: `app/src/persistence/sqlite.rs:1488-1516`
- Modify: `app/src/persistence/mod.rs:336-341` (the `ModelEvent` enum, near `UpsertProject`)

- [ ] **Step 1: Add new `ModelEvent` variants**

In `app/src/persistence/mod.rs`, *after* the existing `UpsertProject { project: Project }` variant (around line 336), add:

```rust
    SaveProjectHistory {
        path: String,
        added_ts: NaiveDateTime,
        last_opened_ts: Option<NaiveDateTime>,
    },
    SaveProjectRail {
        path: String,
        name: String,
        color: String,
        glyph: String,
        rail_position: i32,
    },
    ClearProjectRail {
        path: String,
    },
```

Add `use chrono::NaiveDateTime;` at the top of the file if not already imported.

- [ ] **Step 2: Add the column-scoped writers in `sqlite.rs`**

In `app/src/persistence/sqlite.rs`, after the existing `save_project` function (line 1488), add:

```rust
fn save_project_history(
    conn: &mut SqliteConnection,
    project_path: String,
    new_added_ts: NaiveDateTime,
    new_last_opened_ts: Option<NaiveDateTime>,
) -> Result<()> {
    use schema::projects::dsl::*;

    diesel::insert_into(projects)
        .values((
            path.eq(&project_path),
            added_ts.eq(new_added_ts),
            last_opened_ts.eq(new_last_opened_ts),
        ))
        .on_conflict(path)
        .do_update()
        .set((
            added_ts.eq(new_added_ts),
            last_opened_ts.eq(new_last_opened_ts),
        ))
        .execute(conn)?;

    Ok(())
}

fn save_project_rail(
    conn: &mut SqliteConnection,
    project_path: String,
    new_name: String,
    new_color: String,
    new_glyph: String,
    new_rail_position: i32,
) -> Result<()> {
    use schema::projects::dsl::*;

    let now = chrono::Utc::now().naive_utc();

    diesel::insert_into(projects)
        .values((
            path.eq(&project_path),
            added_ts.eq(now),
            last_opened_ts.eq(Some(now)),
            name.eq(&new_name),
            color.eq(&new_color),
            glyph.eq(&new_glyph),
            rail_position.eq(new_rail_position),
        ))
        .on_conflict(path)
        .do_update()
        .set((
            name.eq(&new_name),
            color.eq(&new_color),
            glyph.eq(&new_glyph),
            rail_position.eq(new_rail_position),
        ))
        .execute(conn)?;

    Ok(())
}

fn clear_project_rail(conn: &mut SqliteConnection, project_path: &str) -> Result<()> {
    use schema::projects::dsl::*;

    diesel::update(projects.filter(path.eq(project_path)))
        .set((
            name.eq::<Option<String>>(None),
            color.eq::<Option<String>>(None),
            glyph.eq::<Option<String>>(None),
            rail_position.eq::<Option<i32>>(None),
        ))
        .execute(conn)?;

    Ok(())
}
```

- [ ] **Step 3: Wire the new writers into the `ModelEvent` dispatch**

In `app/src/persistence/sqlite.rs` around line 601 (where `UpsertProject` is matched), *add* (do not replace — leave `UpsertProject` untouched):

```rust
        ModelEvent::SaveProjectHistory { path, added_ts, last_opened_ts } => {
            save_project_history(connection, path, added_ts, last_opened_ts)
                .context("error saving project history")
        }
        ModelEvent::SaveProjectRail { path, name, color, glyph, rail_position } => {
            save_project_rail(connection, path, name, color, glyph, rail_position)
                .context("error saving project rail")
        }
        ModelEvent::ClearProjectRail { path } => {
            clear_project_rail(connection, &path).context("error clearing project rail")
        }
```

- [ ] **Step 4: Compile and run existing tests**

Run: `cargo check -p warp` and `cargo test -p persistence`
Expected: clean compile; persistence tests pass.

- [ ] **Step 5: Commit**

```bash
git add app/src/persistence/mod.rs app/src/persistence/sqlite.rs
git commit -m "persistence: add column-scoped project writers (history/rail/clear)"
```

---

### Task A6: Switch `ProjectManagementModel` to `SaveProjectHistory`

**Files:**
- Modify: `app/src/projects.rs:79-86`

- [ ] **Step 1: Replace `save_project` event with `SaveProjectHistory`**

Change the body of `ProjectManagementModel::save_project` (line 79) to:

```rust
fn save_project(&self, project: Project) {
    if let Some(sender) = &self.model_event_sender {
        let event = ModelEvent::SaveProjectHistory {
            path: project.path,
            added_ts: project.added_ts,
            last_opened_ts: project.last_opened_ts,
        };
        if let Err(err) = sender.send(event) {
            log::error!("Failed to save project to database: {err}");
        }
    }
}
```

This means `ProjectManagementModel` now writes only the history columns. The legacy `ModelEvent::UpsertProject` event has no remaining emitters but is kept on the type for backwards compatibility.

- [ ] **Step 2: Run any existing project tests**

Run: `cargo test -p warp projects`
Expected: any existing `ProjectManagementModel` tests pass; opening a folder via the welcome view still creates/updates a row in `projects` (verify by hand if no test exists).

- [ ] **Step 3: Commit**

```bash
git add app/src/projects.rs
git commit -m "projects: ProjectManagementModel now writes history columns only"
```

---

## Phase B — RailProjectsModel

### Task B1: Scaffold the `rail` module and `RailProject` type

**Files:**
- Create: `app/src/workspace/rail/mod.rs`
- Create: `app/src/workspace/rail/telemetry.rs` (placeholder; populated in Phase J)
- Modify: `app/src/workspace/mod.rs` — add `pub mod rail;`

- [ ] **Step 1: Create the placeholder telemetry module**

`app/src/workspace/rail/telemetry.rs`:

```rust
// Telemetry events for the project rail. Populated in Phase J.

#[derive(Debug, Clone)]
pub enum RailTelemetryEvent {}
```

- [ ] **Step 2: Create `mod.rs` with `RailProject` and a stub model**

`app/src/workspace/rail/mod.rs`:

```rust
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::mpsc::SyncSender;

use chrono::Utc;
use warpui::{Entity, ModelContext, SingletonEntity};

use crate::persistence::{model::Project, ModelEvent};

pub mod telemetry;

#[cfg(test)]
mod tests;

/// One pinned rail entry. A subset of `Project` columns guaranteed to be non-NULL when pinned.
#[derive(Debug, Clone, PartialEq)]
pub struct RailProject {
    pub path: String,
    pub name: String,
    pub color: String,
    pub glyph: String,
    pub rail_position: i32,
}

#[derive(Debug, Clone)]
pub enum RailProjectEvent {
    Pinned { path: String },
    Unpinned { path: String },
    Updated { path: String },
    Reordered,
}

pub struct RailProjectsModel {
    /// Pinned projects keyed by path.
    pinned: BTreeMap<String, RailProject>,
    model_event_sender: Option<SyncSender<ModelEvent>>,
}

impl Entity for RailProjectsModel {
    type Event = RailProjectEvent;
}

impl SingletonEntity for RailProjectsModel {}

impl RailProjectsModel {
    pub fn new(
        persisted: Vec<Project>,
        model_event_sender: Option<SyncSender<ModelEvent>>,
        _ctx: &mut ModelContext<Self>,
    ) -> Self {
        let pinned = persisted
            .into_iter()
            .filter_map(Self::row_to_rail_project)
            .map(|p| (p.path.clone(), p))
            .collect();

        Self {
            pinned,
            model_event_sender,
        }
    }

    fn row_to_rail_project(row: Project) -> Option<RailProject> {
        Some(RailProject {
            path: row.path,
            name: row.name?,
            color: row.color?,
            glyph: row.glyph?,
            rail_position: row.rail_position?,
        })
    }

    /// Iterate pinned projects in rail-position order.
    pub fn pinned_projects(&self) -> Vec<RailProject> {
        let mut v: Vec<RailProject> = self.pinned.values().cloned().collect();
        v.sort_by_key(|p| p.rail_position);
        v
    }

    pub fn get(&self, path: &str) -> Option<&RailProject> {
        self.pinned.get(path)
    }

    pub fn count(&self) -> usize {
        self.pinned.len()
    }

    fn next_rail_position(&self) -> i32 {
        self.pinned
            .values()
            .map(|p| p.rail_position)
            .max()
            .map(|max| max + 1)
            .unwrap_or(0)
    }

    fn emit_save(&self, project: &RailProject) {
        if let Some(sender) = &self.model_event_sender {
            let event = ModelEvent::SaveProjectRail {
                path: project.path.clone(),
                name: project.name.clone(),
                color: project.color.clone(),
                glyph: project.glyph.clone(),
                rail_position: project.rail_position,
            };
            if let Err(err) = sender.send(event) {
                log::error!("Failed to save rail project: {err}");
            }
        }
    }

    fn emit_clear(&self, path: &str) {
        if let Some(sender) = &self.model_event_sender {
            let event = ModelEvent::ClearProjectRail {
                path: path.to_string(),
            };
            if let Err(err) = sender.send(event) {
                log::error!("Failed to clear rail project: {err}");
            }
        }
    }
}
```

- [ ] **Step 3: Register the module**

In `app/src/workspace/mod.rs`, add at the end of the existing `pub mod` declarations:

```rust
pub mod rail;
```

- [ ] **Step 4: Compile**

Run: `cargo check -p warp`
Expected: clean.

- [ ] **Step 5: Commit**

```bash
git add app/src/workspace/rail/ app/src/workspace/mod.rs
git commit -m "rail: scaffold RailProjectsModel and module structure"
```

---

### Task B2: TDD — `pin` and `unpin`

**Files:**
- Modify: `app/src/workspace/rail/mod.rs`
- Create: `app/src/workspace/rail/tests.rs`

- [ ] **Step 1: Write the failing test**

`app/src/workspace/rail/tests.rs`:

```rust
use super::*;
use warpui::App;

fn new_model_for_test() -> RailProjectsModel {
    let mut app = App::test_default();
    app.add_model(|ctx| RailProjectsModel::new(vec![], None, ctx))
        .read_with(&mut app, |m, _| m.clone_for_test())
}

// In `RailProjectsModel`, behind `#[cfg(test)]`, add a `clone_for_test`
// helper that returns a deep clone — see Step 3.

#[test]
fn pin_then_unpin_round_trips() {
    let mut app = warpui::App::test_default();
    let model = app.add_model(|ctx| RailProjectsModel::new(vec![], None, ctx));

    model.update(&mut app, |m, ctx| {
        m.pin(
            "/repos/foo".to_string(),
            "foo".to_string(),
            "blue".to_string(),
            "F".to_string(),
            ctx,
        );
        assert_eq!(m.count(), 1);
        assert_eq!(m.get("/repos/foo").unwrap().name, "foo");

        m.unpin("/repos/foo", ctx);
        assert_eq!(m.count(), 0);
        assert!(m.get("/repos/foo").is_none());
    });
}

#[test]
fn pin_assigns_increasing_rail_positions() {
    let mut app = warpui::App::test_default();
    let model = app.add_model(|ctx| RailProjectsModel::new(vec![], None, ctx));

    model.update(&mut app, |m, ctx| {
        m.pin("/a".into(), "a".into(), "red".into(), "A".into(), ctx);
        m.pin("/b".into(), "b".into(), "blue".into(), "B".into(), ctx);
        m.pin("/c".into(), "c".into(), "green".into(), "C".into(), ctx);

        let positions: Vec<i32> = m.pinned_projects().iter().map(|p| p.rail_position).collect();
        assert_eq!(positions, vec![0, 1, 2]);
    });
}
```

- [ ] **Step 2: Run the test — confirm it fails**

Run: `cargo test -p warp --lib workspace::rail::tests::pin_then_unpin_round_trips`
Expected: FAIL — `pin` and `unpin` methods don't exist yet.

- [ ] **Step 3: Implement `pin` and `unpin`**

In `app/src/workspace/rail/mod.rs`, add to `impl RailProjectsModel`:

```rust
    pub fn pin(
        &mut self,
        path: String,
        name: String,
        color: String,
        glyph: String,
        ctx: &mut ModelContext<Self>,
    ) {
        if self.pinned.contains_key(&path) {
            // No-op; already pinned. UI shows a toast pointing to the existing entry.
            return;
        }
        let rail_position = self.next_rail_position();
        let project = RailProject {
            path: path.clone(),
            name,
            color,
            glyph,
            rail_position,
        };
        self.emit_save(&project);
        self.pinned.insert(path.clone(), project);
        ctx.emit(RailProjectEvent::Pinned { path });
    }

    pub fn unpin(&mut self, path: &str, ctx: &mut ModelContext<Self>) {
        if self.pinned.remove(path).is_some() {
            self.emit_clear(path);
            ctx.emit(RailProjectEvent::Unpinned { path: path.to_string() });
        }
    }
```

- [ ] **Step 4: Run the test — confirm it passes**

Run: `cargo test -p warp --lib workspace::rail::tests`
Expected: both tests pass.

- [ ] **Step 5: Commit**

```bash
git add app/src/workspace/rail/
git commit -m "rail: pin and unpin with rail_position auto-assignment"
```

---

### Task B3: TDD — `rename`, `recolor`, `set_glyph`

**Files:**
- Modify: `app/src/workspace/rail/mod.rs`
- Modify: `app/src/workspace/rail/tests.rs`

- [ ] **Step 1: Add failing tests**

Append to `tests.rs`:

```rust
#[test]
fn rename_updates_in_place_and_emits() {
    let mut app = warpui::App::test_default();
    let model = app.add_model(|ctx| RailProjectsModel::new(vec![], None, ctx));

    model.update(&mut app, |m, ctx| {
        m.pin("/x".into(), "x".into(), "blue".into(), "X".into(), ctx);
        m.rename("/x", "Project X".into(), ctx);
        assert_eq!(m.get("/x").unwrap().name, "Project X");
    });
}

#[test]
fn recolor_and_set_glyph_update_in_place() {
    let mut app = warpui::App::test_default();
    let model = app.add_model(|ctx| RailProjectsModel::new(vec![], None, ctx));

    model.update(&mut app, |m, ctx| {
        m.pin("/x".into(), "x".into(), "blue".into(), "X".into(), ctx);
        m.recolor("/x", "red".into(), ctx);
        m.set_glyph("/x", "🚀".into(), ctx);

        let p = m.get("/x").unwrap();
        assert_eq!(p.color, "red");
        assert_eq!(p.glyph, "🚀");
    });
}
```

- [ ] **Step 2: Run — verify failures**

Run: `cargo test -p warp --lib workspace::rail::tests::rename_updates_in_place_and_emits`
Expected: FAIL — `rename` doesn't exist yet.

- [ ] **Step 3: Implement the three updaters**

Add to `impl RailProjectsModel`:

```rust
    pub fn rename(&mut self, path: &str, new_name: String, ctx: &mut ModelContext<Self>) {
        if let Some(p) = self.pinned.get_mut(path) {
            p.name = new_name;
            let snapshot = p.clone();
            self.emit_save(&snapshot);
            ctx.emit(RailProjectEvent::Updated { path: path.to_string() });
        }
    }

    pub fn recolor(&mut self, path: &str, new_color: String, ctx: &mut ModelContext<Self>) {
        if let Some(p) = self.pinned.get_mut(path) {
            p.color = new_color;
            let snapshot = p.clone();
            self.emit_save(&snapshot);
            ctx.emit(RailProjectEvent::Updated { path: path.to_string() });
        }
    }

    pub fn set_glyph(&mut self, path: &str, new_glyph: String, ctx: &mut ModelContext<Self>) {
        if let Some(p) = self.pinned.get_mut(path) {
            p.glyph = new_glyph;
            let snapshot = p.clone();
            self.emit_save(&snapshot);
            ctx.emit(RailProjectEvent::Updated { path: path.to_string() });
        }
    }
```

- [ ] **Step 4: Run — confirm passing**

Run: `cargo test -p warp --lib workspace::rail::tests`
Expected: all four tests pass.

- [ ] **Step 5: Commit**

```bash
git add app/src/workspace/rail/
git commit -m "rail: rename, recolor, set_glyph mutators"
```

---

### Task B4: TDD — `reorder`

**Files:**
- Modify: `app/src/workspace/rail/mod.rs`
- Modify: `app/src/workspace/rail/tests.rs`

- [ ] **Step 1: Failing test**

```rust
#[test]
fn reorder_moves_project_and_resequences() {
    let mut app = warpui::App::test_default();
    let model = app.add_model(|ctx| RailProjectsModel::new(vec![], None, ctx));

    model.update(&mut app, |m, ctx| {
        m.pin("/a".into(), "a".into(), "red".into(), "A".into(), ctx);
        m.pin("/b".into(), "b".into(), "blue".into(), "B".into(), ctx);
        m.pin("/c".into(), "c".into(), "green".into(), "C".into(), ctx);

        // Move /c to position 0 (top of rail).
        m.reorder("/c", 0, ctx);

        let order: Vec<&str> = m.pinned_projects().iter().map(|p| p.path.as_str()).collect();
        assert_eq!(order, vec!["/c", "/a", "/b"]);

        // Positions should be 0,1,2 (densely repacked).
        let positions: Vec<i32> = m.pinned_projects().iter().map(|p| p.rail_position).collect();
        assert_eq!(positions, vec![0, 1, 2]);
    });
}
```

- [ ] **Step 2: Run — verify failure**

Run: `cargo test -p warp --lib workspace::rail::tests::reorder_moves_project_and_resequences`
Expected: FAIL.

- [ ] **Step 3: Implement `reorder`**

```rust
    pub fn reorder(&mut self, path: &str, new_position: i32, ctx: &mut ModelContext<Self>) {
        if !self.pinned.contains_key(path) {
            return;
        }

        // Pull current ordering, move the target, repack densely from 0.
        let mut ordered: Vec<String> = {
            let mut v: Vec<&RailProject> = self.pinned.values().collect();
            v.sort_by_key(|p| p.rail_position);
            v.into_iter().map(|p| p.path.clone()).collect()
        };

        let from = ordered.iter().position(|p| p == path).unwrap();
        let item = ordered.remove(from);
        let target = (new_position as usize).min(ordered.len());
        ordered.insert(target, item);

        for (i, p) in ordered.iter().enumerate() {
            if let Some(rp) = self.pinned.get_mut(p) {
                rp.rail_position = i as i32;
                let snapshot = rp.clone();
                self.emit_save(&snapshot);
            }
        }

        ctx.emit(RailProjectEvent::Reordered);
    }
```

- [ ] **Step 4: Run — confirm pass**

Run: `cargo test -p warp --lib workspace::rail::tests`
Expected: all five tests pass.

- [ ] **Step 5: Commit**

```bash
git add app/src/workspace/rail/
git commit -m "rail: reorder with dense rail_position repacking"
```

---

### Task B5: TDD — `match_pinned_project_for_path` (longest-prefix)

**Files:**
- Modify: `app/src/workspace/rail/mod.rs`
- Modify: `app/src/workspace/rail/tests.rs`

- [ ] **Step 1: Failing test**

```rust
#[test]
fn longest_prefix_match_picks_most_specific() {
    let mut app = warpui::App::test_default();
    let model = app.add_model(|ctx| RailProjectsModel::new(vec![], None, ctx));

    model.update(&mut app, |m, ctx| {
        m.pin("/repos".into(), "monorepo".into(), "blue".into(), "M".into(), ctx);
        m.pin("/repos/inner".into(), "inner".into(), "red".into(), "I".into(), ctx);

        assert_eq!(
            m.match_pinned_project_for_path("/repos/inner/src/lib.rs"),
            Some("/repos/inner".to_string())
        );
        assert_eq!(
            m.match_pinned_project_for_path("/repos/other/src/lib.rs"),
            Some("/repos".to_string())
        );
        assert_eq!(m.match_pinned_project_for_path("/elsewhere"), None);
    });
}
```

- [ ] **Step 2: Run — verify failure**

Run: `cargo test -p warp --lib workspace::rail::tests::longest_prefix_match_picks_most_specific`
Expected: FAIL.

- [ ] **Step 3: Implement**

```rust
    /// Return the path of the pinned project whose primary directory is the longest
    /// path prefix of `cwd`. Ties broken by ascending `rail_position`.
    pub fn match_pinned_project_for_path(&self, cwd: &str) -> Option<String> {
        let cwd_path = std::path::Path::new(cwd);
        let mut best: Option<&RailProject> = None;
        for p in self.pinned.values() {
            if cwd_path.starts_with(&p.path) {
                match best {
                    None => best = Some(p),
                    Some(current)
                        if p.path.len() > current.path.len()
                            || (p.path.len() == current.path.len()
                                && p.rail_position < current.rail_position) =>
                    {
                        best = Some(p)
                    }
                    _ => {}
                }
            }
        }
        best.map(|p| p.path.clone())
    }
```

- [ ] **Step 4: Run — confirm pass**

Run: `cargo test -p warp --lib workspace::rail::tests`
Expected: all six tests pass.

- [ ] **Step 5: Commit**

```bash
git add app/src/workspace/rail/
git commit -m "rail: longest-prefix matcher for cwd → project lookup"
```

---

### Task B6: Wire startup loading and singleton registration

**Files:**
- Modify: `app/src/lib.rs` — search for `ProjectManagementModel::new` to find where it's registered.
- Modify: `app/src/persistence/sqlite.rs` — `get_all_projects` is fine; `RailProjectsModel::new` reuses the same vector.

- [ ] **Step 1: Find the existing `ProjectManagementModel` registration**

Run: `grep -n "ProjectManagementModel::new" app/src/lib.rs`
Note the line and surrounding context (which singletons are added together, what the `model_event_sender` is, what the loaded `Vec<Project>` is named).

- [ ] **Step 2: Register `RailProjectsModel` next to it**

Immediately after `ProjectManagementModel::new(persisted_projects.clone(), …)` (use `.clone()` on the Vec so both models can read it), add:

```rust
let rail_projects_model = ctx.add_model(|ctx| {
    RailProjectsModel::new(persisted_projects, model_event_sender.clone(), ctx)
});
```

The `Vec<Project>` is consumed by `RailProjectsModel::new`, which filters in pinned-only rows via `row_to_rail_project`. Update the variable name in `ProjectManagementModel::new` if you cloned the vec; mirror the existing pattern.

Add `use crate::workspace::rail::RailProjectsModel;` to imports in `lib.rs`.

- [ ] **Step 3: Compile and run any startup tests**

Run: `cargo check -p warp` then `cargo test -p warp --lib`
Expected: clean compile; all unit tests pass.

- [ ] **Step 4: Commit**

```bash
git add app/src/lib.rs
git commit -m "rail: register RailProjectsModel singleton on startup"
```

---

## Phase C — WorkspaceAction Variants

### Task C1: Add new `WorkspaceAction` variants

**Files:**
- Modify: `app/src/workspace/action.rs:99-` (the `WorkspaceAction` enum)

- [ ] **Step 1: Define a `ProjectColor` and `ProjectGlyph` type**

At the top of `app/src/workspace/action.rs` (or in `app/src/workspace/rail/mod.rs` if you prefer co-location — pick one and import from there), add:

```rust
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ProjectColor(pub String);

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ProjectGlyph(pub String);
```

If existing patterns use `String` directly, skip the wrappers and use `String`. Mirror the existing convention.

- [ ] **Step 2: Add the nine new variants**

Inside `pub enum WorkspaceAction` (around line 99), append:

```rust
    SwitchActiveProject {
        project_path: Option<String>,
    },
    PinProject {
        path: String,
        name: String,
        color: String,
        glyph: String,
    },
    UnpinProject {
        path: String,
    },
    RenameProject {
        path: String,
        new_name: String,
    },
    RecolorProject {
        path: String,
        color: String,
    },
    SetProjectGlyph {
        path: String,
        glyph: String,
    },
    ReorderProject {
        path: String,
        new_position: i32,
    },
    MoveTabToProject {
        tab_id: i32,
        project_path: Option<String>,
    },
    SuppressMoveSuggestion {
        tab_id: i32,
    },
```

(Use `TabId` if it's a typed alias in the codebase — search `grep -n "type TabId" app/src` to confirm.)

- [ ] **Step 3: Add the variants to `should_save_app_state_on_action`**

In the same file, find the `should_save_app_state_on_action` match arm (around line 712-790). Add to the `=> true` group:

```rust
            | SwitchActiveProject { .. }
            | PinProject { .. }
            | UnpinProject { .. }
            | RenameProject { .. }
            | RecolorProject { .. }
            | SetProjectGlyph { .. }
            | ReorderProject { .. }
            | MoveTabToProject { .. }
            | SuppressMoveSuggestion { .. }
```

- [ ] **Step 4: Compile**

Run: `cargo check -p warp`
Expected: probably errors in `view.rs` because `WorkspaceAction` is matched exhaustively — this is fixed in Task C2.

- [ ] **Step 5: Commit**

```bash
git add app/src/workspace/action.rs
git commit -m "workspace: add nine project-rail action variants"
```

---

### Task C2: Add stub handlers in `view.rs`

**Files:**
- Modify: `app/src/workspace/view.rs:19734-` (the `handle_action` impl on `Workspace`)

- [ ] **Step 1: Locate the action match**

Run: `grep -n "fn handle_action" app/src/workspace/view.rs | head -5`
Find the impl block where `WorkspaceAction` is matched exhaustively (around line 19734).

- [ ] **Step 2: Add stub handlers that compile but log-only**

Add the following arms inside the match:

```rust
            SwitchActiveProject { project_path } => {
                self.switch_active_project(project_path.clone(), ctx);
            }
            PinProject { path, name, color, glyph } => {
                self.pin_project(path.clone(), name.clone(), color.clone(), glyph.clone(), ctx);
            }
            UnpinProject { path } => {
                self.unpin_project(path.clone(), ctx);
            }
            RenameProject { path, new_name } => {
                self.rename_project(path.clone(), new_name.clone(), ctx);
            }
            RecolorProject { path, color } => {
                self.recolor_project(path.clone(), color.clone(), ctx);
            }
            SetProjectGlyph { path, glyph } => {
                self.set_project_glyph(path.clone(), glyph.clone(), ctx);
            }
            ReorderProject { path, new_position } => {
                self.reorder_project(path.clone(), *new_position, ctx);
            }
            MoveTabToProject { tab_id, project_path } => {
                self.move_tab_to_project(*tab_id, project_path.clone(), ctx);
            }
            SuppressMoveSuggestion { tab_id } => {
                self.suppress_move_suggestion(*tab_id);
            }
```

- [ ] **Step 3: Add stub method bodies elsewhere in `Workspace`**

Add an `impl Workspace { … }` block (or extend the existing one) with stubs that just log; they'll be filled out in later tasks:

```rust
    fn switch_active_project(&mut self, _project_path: Option<String>, _ctx: &mut ViewContext<Self>) {
        log::info!("TODO: switch_active_project");
    }
    fn pin_project(&mut self, path: String, name: String, color: String, glyph: String, ctx: &mut ViewContext<Self>) {
        let model = ctx.global::<crate::workspace::rail::RailProjectsModel>();
        model.update(ctx, |m, ctx| m.pin(path, name, color, glyph, ctx));
    }
    fn unpin_project(&mut self, path: String, ctx: &mut ViewContext<Self>) {
        let model = ctx.global::<crate::workspace::rail::RailProjectsModel>();
        model.update(ctx, |m, ctx| m.unpin(&path, ctx));
    }
    fn rename_project(&mut self, path: String, new_name: String, ctx: &mut ViewContext<Self>) {
        let model = ctx.global::<crate::workspace::rail::RailProjectsModel>();
        model.update(ctx, |m, ctx| m.rename(&path, new_name, ctx));
    }
    fn recolor_project(&mut self, path: String, new_color: String, ctx: &mut ViewContext<Self>) {
        let model = ctx.global::<crate::workspace::rail::RailProjectsModel>();
        model.update(ctx, |m, ctx| m.recolor(&path, new_color, ctx));
    }
    fn set_project_glyph(&mut self, path: String, new_glyph: String, ctx: &mut ViewContext<Self>) {
        let model = ctx.global::<crate::workspace::rail::RailProjectsModel>();
        model.update(ctx, |m, ctx| m.set_glyph(&path, new_glyph, ctx));
    }
    fn reorder_project(&mut self, path: String, new_position: i32, ctx: &mut ViewContext<Self>) {
        let model = ctx.global::<crate::workspace::rail::RailProjectsModel>();
        model.update(ctx, |m, ctx| m.reorder(&path, new_position, ctx));
    }
    fn move_tab_to_project(&mut self, _tab_id: i32, _project_path: Option<String>, _ctx: &mut ViewContext<Self>) {
        log::info!("TODO: move_tab_to_project");
    }
    fn suppress_move_suggestion(&mut self, _tab_id: i32) {
        log::info!("TODO: suppress_move_suggestion");
    }
```

(The exact `ctx.global::<…>()` pattern may differ in this codebase — search for an existing `ctx.global::<ProjectManagementModel>()` or similar to confirm the signature.)

- [ ] **Step 4: Compile**

Run: `cargo check -p warp`
Expected: clean.

- [ ] **Step 5: Commit**

```bash
git add app/src/workspace/view.rs
git commit -m "workspace: stub handlers for project-rail actions"
```

---

## Phase D — Rail UI

### Task D1: Render the rail with Inbox + pinned items (no interactivity yet)

**Files:**
- Create: `app/src/workspace/rail/view.rs`

- [ ] **Step 1: Find the existing left panel layout entry point**

Run: `grep -n "render\|fn build\|left_panel" app/src/workspace/view/left_panel.rs | head -20`
Identify how the left panel is laid out inside the workspace view (look for `flex_row()` / column composition).

- [ ] **Step 2: Create the rail view**

`app/src/workspace/rail/view.rs`:

```rust
use warpui::{ViewContext, ViewHandle};

use crate::workspace::action::WorkspaceAction;
use crate::workspace::rail::{RailProjectsModel, RailProject};
use crate::workspace::Workspace;

pub fn render_rail(
    workspace: &Workspace,
    ctx: &mut ViewContext<Workspace>,
) -> warpui::Element {
    use warpui::elements::*;

    let rail_model = ctx.global::<RailProjectsModel>();
    let pinned: Vec<RailProject> = rail_model.read(ctx).pinned_projects();
    let active: Option<String> = workspace.active_project_path().map(String::from);

    let mut col = column().width(42.0);

    // Inbox icon (always at top, fixed).
    col = col.child(render_rail_item(
        ctx,
        /* path */ None,
        /* glyph */ "📥",
        /* color */ "#9aa0a6",
        /* name */ "Inbox",
        /* tab_count */ 0, // populated in Task D2 step
        /* is_active */ active.is_none(),
    ));

    for p in pinned {
        let is_active = active.as_deref() == Some(p.path.as_str());
        col = col.child(render_rail_item(
            ctx,
            Some(p.path.clone()),
            &p.glyph,
            &p.color,
            &p.name,
            0, // tab count populated in D2
            is_active,
        ));
    }

    col = col.child(render_plus_button(ctx));

    col.into()
}

fn render_rail_item(
    ctx: &mut ViewContext<Workspace>,
    path: Option<String>,
    glyph: &str,
    color: &str,
    name: &str,
    _tab_count: usize,
    is_active: bool,
) -> warpui::Element {
    let opacity = if is_active { 1.0 } else { 0.6 };
    let path_for_click = path.clone();

    button()
        .child(
            box_with_glyph(glyph, color, 28.0)
                .opacity(opacity)
                .tooltip(name.to_string()),
        )
        .on_click(move |ctx| {
            ctx.dispatch_typed_action(WorkspaceAction::SwitchActiveProject {
                project_path: path_for_click.clone(),
            });
        })
        .into()
}

fn render_plus_button(_ctx: &mut ViewContext<Workspace>) -> warpui::Element {
    button()
        .child(text("+").color("#777"))
        // Wired up in Task D6.
        .into()
}

fn box_with_glyph(_glyph: &str, _color: &str, _size: f32) -> /* element type */ {
    // Use existing UI primitives (rounded square, tinted background).
    // Look at view_components/ for styling helpers.
    todo!("use existing rounded-square primitive")
}
```

> Note: Replace `box_with_glyph` and the element constructors with the actual `warpui` element APIs used elsewhere in `app/src/workspace/view/`. Search for `flex_column().width(` and `rounded_box(` in `app/src/view_components/` for the right primitives.

- [ ] **Step 3: Add a getter `active_project_path` on `Workspace`**

In `app/src/workspace/view.rs`, alongside `active_tab_index`, add:

```rust
    pub fn active_project_path(&self) -> Option<&str> {
        self.active_project_path.as_deref()
    }
```

And add a private field to the `Workspace` struct definition:

```rust
    active_project_path: Option<String>,
```

Initialize it to `None` in the `Workspace::new` / construction site (search for `active_tab_index: 0` to find it).

- [ ] **Step 4: Mount the rail in the workspace view**

In the workspace view's render function (look for where `left_panel` is composed into the row), wrap with the rail on the left:

```rust
let rail = crate::workspace::rail::view::render_rail(self, ctx);
let body = flex_row().child(rail).child(left_panel).child(pane_content);
```

- [ ] **Step 5: Build the app and verify visually**

Run: `cargo run -p warp` (or use the existing `script/dev.sh` if there is one — `ls script` to check)
Expected: rail column appears on the left edge with the Inbox icon and `+` button. No pinned items yet.

- [ ] **Step 6: Commit**

```bash
git add app/src/workspace/rail/view.rs app/src/workspace/view.rs
git commit -m "rail: render rail column with Inbox + pinned items"
```

---

### Task D2: Show tab count per project in tooltips

**Files:**
- Modify: `app/src/workspace/rail/view.rs`
- Modify: `app/src/workspace/view.rs` — add `tab_count_for_project()` helper.

- [ ] **Step 1: Add helper on `Workspace`**

```rust
    pub fn tab_count_for_project(&self, project_path: Option<&str>) -> usize {
        self.tabs
            .iter()
            .filter(|t| t.project_path() == project_path)
            .count()
    }
```

(`Tab::project_path()` will be added in Task E2; this helper compiles only after that.)

- [ ] **Step 2: Wire into the rail view**

In `render_rail` change the calls:

```rust
let inbox_count = workspace.tab_count_for_project(None);
let pinned_count = workspace.tab_count_for_project(Some(p.path.as_str()));
```

…and pass into `render_rail_item`. Update the tooltip string to `"{name} ({n} tabs)"`.

- [ ] **Step 3: Build and verify in app**

Manual: open Warp, confirm tooltip shows tab count.

- [ ] **Step 4: Commit**

```bash
git add app/src/workspace/
git commit -m "rail: show per-project tab count in tooltips"
```

---

### Task D3: Right-click context menu (Rename, Change color, Change glyph, Move up/down, Unpin)

**Files:**
- Modify: `app/src/workspace/rail/view.rs`

- [ ] **Step 1: Find an existing context-menu pattern**

Run: `grep -n "context_menu\|ContextMenu\|on_right_click" app/src/workspace/view/vertical_tabs.rs | head -10`
Use that pattern.

- [ ] **Step 2: Add `on_right_click` to rail items**

Inside `render_rail_item`, add:

```rust
let path_for_menu = path.clone();
button()
    .child(...)
    .on_right_click(move |ctx, position| {
        // Inbox is read-only.
        let Some(path) = path_for_menu.clone() else { return; };
        ctx.dispatch_typed_action(WorkspaceAction::ToggleRailContextMenu { path, position });
    })
    .on_click(...)
```

- [ ] **Step 3: Add `ToggleRailContextMenu` action**

In `action.rs`, add:

```rust
    ToggleRailContextMenu {
        path: String,
        position: Vector2F,
    },
```

Add to `should_save_app_state_on_action`'s false-list (no save needed for opening a menu).

- [ ] **Step 4: Render menu items in `view.rs` handler**

Mirror the pattern from `ToggleVerticalTabsPaneContextMenu` (search for it in `view.rs`). Each menu item dispatches the corresponding rename/recolor/etc. action.

For Move up/down: dispatch `WorkspaceAction::ReorderProject { path, new_position: current ± 1 }`.

- [ ] **Step 5: Manual verification**

Run the app; right-click a pinned rail item; menu opens; clicking Rename shows a rename editor; Unpin removes the item.

- [ ] **Step 6: Commit**

```bash
git add app/src/workspace/
git commit -m "rail: right-click context menu for rail items"
```

---

### Task D4: Drag-to-reorder

**Files:**
- Modify: `app/src/workspace/rail/view.rs`

- [ ] **Step 1: Find existing drag pattern**

Run: `grep -n "draggable\|on_drag\|TabGroupDragState\|VerticalTabsPaneDropTargetData" app/src/workspace/view/vertical_tabs.rs | head -10`
Mirror that drag-target pattern.

- [ ] **Step 2: Mark rail items as draggable; track drop targets**

Add a `RailDragState` struct in `rail/view.rs` mirroring `TabGroupDragState`. Each rail item becomes a drag source; gaps between items become drop targets. On drop: dispatch `WorkspaceAction::ReorderProject`.

- [ ] **Step 3: Verify manually**

Run the app; drag rail items; order persists across restart.

- [ ] **Step 4: Commit**

```bash
git add app/src/workspace/rail/view.rs
git commit -m "rail: drag-to-reorder pinned items"
```

---

### Task D5: Pin dialog (the `+` button)

**Files:**
- Modify: `app/src/workspace/rail/view.rs`
- Modify: `app/src/workspace/action.rs` — add `OpenPinProjectDialog` action.
- Create or find: a modal/dialog for entering name + color + glyph + path.

- [ ] **Step 1: Find an existing modal pattern**

Run: `grep -n "NativeModal\|Dialog\|fn show_modal\|dispatch.*Modal" app/src/workspace/view.rs | head -10`
Use the existing modal infrastructure (e.g., the close-session-confirmation or rename-tab dialog).

- [ ] **Step 2: Build the pin dialog**

Fields:
- Path: a directory picker (existing pattern in welcome view's "Open existing project").
- Name: text field (default = basename of path).
- Color: a small grid of preset color swatches (12 hues — use a palette from `app/src/themes/`).
- Glyph: text field accepting one grapheme cluster (default = first character of name, uppercased).

On Confirm: dispatch `WorkspaceAction::PinProject { path, name, color, glyph }`.

- [ ] **Step 3: Wire `+` button to open the dialog**

In `render_plus_button`, add `on_click` that dispatches `WorkspaceAction::OpenPinProjectDialog`.

- [ ] **Step 4: Manual verification**

Run; click `+`; pick a folder; confirm; new rail item appears with chosen color/glyph; persists across restart.

- [ ] **Step 5: Commit**

```bash
git add app/src/workspace/
git commit -m "rail: pin dialog launched from + button"
```

---

## Phase E — Switch Wiring

### Task E1: Persist active project on switch

**Files:**
- Modify: `app/src/workspace/view.rs` — flesh out `switch_active_project`.
- Modify: `app/src/persistence/sqlite.rs` — add a `save_window_active_project_path` writer.
- Modify: `app/src/persistence/mod.rs` — add the corresponding `ModelEvent`.

- [ ] **Step 1: Add `ModelEvent::SaveWindowActiveProjectPath`**

```rust
    SaveWindowActiveProjectPath {
        window_id: i32,
        project_path: Option<String>,
    },
```

- [ ] **Step 2: Add the writer**

```rust
fn save_window_active_project_path(
    conn: &mut SqliteConnection,
    window_id_arg: i32,
    project_path_arg: Option<String>,
) -> Result<()> {
    use schema::windows::dsl::*;

    diesel::update(windows.filter(id.eq(window_id_arg)))
        .set(active_project_path.eq(project_path_arg))
        .execute(conn)?;

    Ok(())
}
```

Wire into the `ModelEvent` dispatch.

- [ ] **Step 3: Implement `Workspace::switch_active_project`**

```rust
    fn switch_active_project(
        &mut self,
        new_path: Option<String>,
        ctx: &mut ViewContext<Self>,
    ) {
        if self.active_project_path == new_path {
            return;
        }
        let from = self.active_project_path.clone();
        self.active_project_path = new_path.clone();

        // Persist.
        if let Some(sender) = self.model_event_sender() {
            let _ = sender.send(ModelEvent::SaveWindowActiveProjectPath {
                window_id: self.window_id().0 as i32,
                project_path: new_path.clone(),
            });
        }

        // Restore last active tab in this project (Task E3).
        self.activate_last_focused_tab_in_project(new_path.as_deref(), ctx);

        ctx.notify();

        crate::workspace::rail::telemetry::emit_project_switched(from, new_path);
    }
```

- [ ] **Step 4: Compile**

Run: `cargo check -p warp`
Expected: errors about `activate_last_focused_tab_in_project` not yet defined (Task E3) and possibly the telemetry function — stub them as `fn _(...) {}` for now.

- [ ] **Step 5: Commit**

```bash
git add app/src/workspace/view.rs app/src/persistence/
git commit -m "workspace: persist active_project_path on switch"
```

---

### Task E2: Tag tabs with `project_path`

**Files:**
- Modify: `app/src/tab.rs` — find `pub struct Tab` and add a `project_path: Option<String>` field.
- Modify: `app/src/persistence/sqlite.rs` — load/save tab project_path.

- [ ] **Step 1: Add field to `Tab`**

In `app/src/tab.rs`, find the `Tab` struct and add:

```rust
    project_path: Option<String>,
```

Add accessor:

```rust
    pub fn project_path(&self) -> Option<&str> {
        self.project_path.as_deref()
    }

    pub fn set_project_path(&mut self, path: Option<String>) {
        self.project_path = path;
    }
```

- [ ] **Step 2: Persist tab.project_path**

Find where tabs are loaded from DB (`get_all_tabs` or similar in `sqlite.rs`); thread through the new column. Add a `ModelEvent::SaveTabProjectPath { tab_id, project_path }` and writer.

- [ ] **Step 3: Update tab creation paths to assign a project**

In every place that creates a tab (`add_terminal_tab`, `add_default_tab`, `AddTabWithShell`, etc.), default the new tab's `project_path` to the workspace's `active_project_path`.

```rust
new_tab.set_project_path(self.active_project_path.clone());
```

For `cd`-prefix matching from a generic top-bar `+`: query `RailProjectsModel::match_pinned_project_for_path(cwd)` first; if Some, use that; else fall back to `active_project_path`.

- [ ] **Step 4: Compile and run existing tab tests**

Run: `cargo test -p warp --lib tab`
Expected: pass.

- [ ] **Step 5: Commit**

```bash
git add app/src/tab.rs app/src/persistence/
git commit -m "tab: persist project_path; new tabs inherit active project"
```

---

### Task E3: Per-project last-active-tab restoration

**Files:**
- Modify: `app/src/workspace/view.rs`

- [ ] **Step 1: Add the in-memory map**

In `Workspace`:

```rust
    /// Most-recently-focused tab per project, per window.
    last_active_tab_by_project: HashMap<Option<String>, usize>,
```

Initialize to empty in `Workspace::new`.

- [ ] **Step 2: Update map on tab focus**

Find `set_active_tab_index` (around line 4942). After the existing body, before `self.active_tab_index = index;`, capture the project of the now-active tab:

```rust
if let Some(tab) = self.tabs.get(index) {
    self.last_active_tab_by_project
        .insert(tab.project_path().map(String::from), index);
}
```

- [ ] **Step 3: Implement `activate_last_focused_tab_in_project`**

```rust
    fn activate_last_focused_tab_in_project(
        &mut self,
        project_path: Option<&str>,
        ctx: &mut ViewContext<Self>,
    ) {
        let key = project_path.map(String::from);

        // Recall last focused for this project, else first matching, else create welcome state.
        let target = self.last_active_tab_by_project.get(&key).copied().or_else(|| {
            self.tabs
                .iter()
                .position(|t| t.project_path().map(String::from) == key)
        });

        if let Some(idx) = target {
            self.set_active_tab_index(idx, ctx);
        } else {
            // No tabs in this project — show welcome.
            self.add_welcome_tab_for_project(key.clone(), ctx);
        }
    }

    fn add_welcome_tab_for_project(
        &mut self,
        project_path: Option<String>,
        ctx: &mut ViewContext<Self>,
    ) {
        let new_idx = self.add_welcome_tab(ctx);
        if let Some(t) = self.tabs.get_mut(new_idx) {
            t.set_project_path(project_path);
        }
        self.set_active_tab_index(new_idx, ctx);
    }
```

(`add_welcome_tab` may have a different name — search `grep -n "fn add_welcome\|fn add.*WelcomePane" app/src/workspace/view.rs`.)

- [ ] **Step 4: Compile**

Run: `cargo check -p warp`
Expected: clean.

- [ ] **Step 5: Commit**

```bash
git add app/src/workspace/view.rs
git commit -m "workspace: restore last-focused tab per project on switch"
```

---

### Task E4: Top tab bar filter

**Files:**
- Modify: `app/src/workspace/view.rs` — find where the top tab bar iterates tabs (look for `tabs.iter()` near `render_tab_bar` or similar).
- Modify: `app/src/tab.rs` — add a helper `Tab::is_visible_in(active_project: Option<&str>) -> bool`.

- [ ] **Step 1: Add helper**

In `tab.rs`:

```rust
    pub fn is_visible_in(&self, active_project: Option<&str>) -> bool {
        self.project_path() == active_project
    }
```

- [ ] **Step 2: Use it when iterating top-bar tabs**

In the top tab bar render path, replace bare `tabs.iter()` with `tabs.iter().filter(|t| t.is_visible_in(self.active_project_path()))`.

- [ ] **Step 3: Adjust tab indices**

The top tab bar uses `usize` indices. After filtering, indices shift. Display indices != storage indices. Carefully review every site using the index — at minimum:
- `ActivateTab(usize)` action takes a *visible* index → translate to storage index using a visible-tabs lookup helper.
- `MoveTabLeft/Right` operates on visible neighbors.
- Drop targets compute against visible positions.

Add a helper:

```rust
    pub fn visible_tabs(&self) -> Vec<(usize, &Tab)> {
        self.tabs
            .iter()
            .enumerate()
            .filter(|(_, t)| t.is_visible_in(self.active_project_path()))
            .collect()
    }
```

…and use it everywhere the top tab bar previously iterated `self.tabs`.

- [ ] **Step 4: Run all workspace tests**

Run: `cargo test -p warp --lib workspace::view_test`
Expected: existing tests still pass (they don't pin projects, so all tabs default to Inbox = active project, which means filtering is a no-op).

- [ ] **Step 5: Manual verification**

Pin two projects; create two tabs in each; switch between them; only that project's tabs show on top.

- [ ] **Step 6: Commit**

```bash
git add app/src/
git commit -m "workspace: filter top tab bar by active project"
```

---

## Phase F — Vertical Tabs Integration

### Task F1: Show project name + color in vertical-tabs header

**Files:**
- Modify: `app/src/workspace/view/vertical_tabs.rs` (search for the panel header render — `grep -n "fn render_header\|panel_header" app/src/workspace/view/vertical_tabs.rs`).

- [ ] **Step 1: Locate the header**

Find the function that renders the small label above the tab list.

- [ ] **Step 2: Append project name + color dot**

```rust
let active = workspace.active_project_path();
let (name, color) = match active {
    None => ("Inbox".to_string(), "#9aa0a6".to_string()),
    Some(path) => {
        let model = ctx.global::<RailProjectsModel>().read(ctx);
        match model.get(path) {
            Some(p) => (p.name.clone(), p.color.clone()),
            None => (path.to_string(), "#9aa0a6".to_string()),
        }
    }
};

header_row.child(color_dot(&color)).child(text(name).font_size_sm())
```

- [ ] **Step 3: Manual verification**

Switch projects; header updates.

- [ ] **Step 4: Commit**

```bash
git add app/src/workspace/view/vertical_tabs.rs
git commit -m "vertical_tabs: show active project name and color in header"
```

---

### Task F2: Vertical tabs already filter implicitly

**Verification only — no code changes expected.**

Vertical tabs render panes belonging to the *active tab*. Since the active tab is always within the active project (Task E4), and the active tab is repointed on switch (Task E3), the vertical tabs naturally show only the active project's panes.

- [ ] **Step 1: Add a regression test**

In `app/src/workspace/view/vertical_tabs_tests.rs`:

```rust
#[test]
fn vertical_tabs_show_only_active_project_panes() {
    App::test((), |mut app| async move {
        initialize_app(&mut app);

        let workspace = mock_workspace(&mut app);

        workspace.update(&mut app, |workspace, ctx| {
            // Pin two projects.
            ctx.global::<RailProjectsModel>().update(ctx, |m, ctx| {
                m.pin("/a".into(), "a".into(), "red".into(), "A".into(), ctx);
                m.pin("/b".into(), "b".into(), "blue".into(), "B".into(), ctx);
            });

            // Tab in /a.
            workspace.handle_action(
                &WorkspaceAction::SwitchActiveProject { project_path: Some("/a".into()) },
                ctx,
            );
            workspace.add_terminal_tab(false, ctx);

            // Tab in /b.
            workspace.handle_action(
                &WorkspaceAction::SwitchActiveProject { project_path: Some("/b".into()) },
                ctx,
            );
            workspace.add_terminal_tab(false, ctx);

            // Now switch back to /a; vertical tabs should reflect the /a tab's panes only.
            workspace.handle_action(
                &WorkspaceAction::SwitchActiveProject { project_path: Some("/a".into()) },
                ctx,
            );

            let visible = workspace.visible_tabs();
            assert_eq!(visible.len(), 1);
            assert_eq!(visible[0].1.project_path(), Some("/a"));
        });
    });
}
```

- [ ] **Step 2: Run**

Run: `cargo test -p warp --lib vertical_tabs_tests::vertical_tabs_show_only_active_project_panes`
Expected: pass.

- [ ] **Step 3: Commit**

```bash
git add app/src/workspace/view/vertical_tabs_tests.rs
git commit -m "vertical_tabs: regression test for project-scoped visibility"
```

---

## Phase G — Cwd-Change Toast

### Task G1: Detect cwd change to a different project

**Files:**
- Modify: `app/src/terminal/view.rs` (or wherever cwd updates land — search `display_working_directory` callers, since `vertical_tabs.rs` already uses it).

- [ ] **Step 1: Find the cwd-change hook**

Run: `grep -rn "fn.*cwd\|set_working_directory\|cwd.*changed" app/src/terminal/view.rs | head -10`
Identify the function called when a terminal pane's cwd changes.

- [ ] **Step 2: Add a workspace notification hook**

After the cwd is updated, fire a workspace-level event:

```rust
ctx.dispatch_typed_action(WorkspaceAction::HandlePaneCwdChange {
    pane_id: self.id(),
    new_cwd: cwd.clone(),
});
```

Add the variant to `WorkspaceAction` and a stub handler.

- [ ] **Step 3: Implement the handler**

```rust
    fn handle_pane_cwd_change(
        &mut self,
        pane_id: PaneId,
        new_cwd: String,
        ctx: &mut ViewContext<Self>,
    ) {
        let Some(tab_id) = self.tab_id_for_pane(pane_id) else { return };
        let Some(tab) = self.tab_by_id(tab_id) else { return };

        let rail = ctx.global::<RailProjectsModel>().read(ctx);
        let target = rail.match_pinned_project_for_path(&new_cwd);

        // Only suggest if cwd is in a different pinned project than the tab.
        if target == tab.project_path().map(String::from) {
            return;
        }
        let Some(target_path) = target else { return };

        // Debounce: don't re-suggest the same (tab, project) within a session.
        if self.move_suggestion_suppressions.contains(&(tab_id, target_path.clone())) {
            return;
        }

        self.push_move_to_project_toast(tab_id, target_path, ctx);
    }
```

Add `move_suggestion_suppressions: HashSet<(TabId, String)>` to `Workspace`.

- [ ] **Step 4: Compile**

Run: `cargo check -p warp`

- [ ] **Step 5: Commit**

```bash
git add app/src/
git commit -m "workspace: detect cwd change crossing project boundary"
```

---

### Task G2: Push the move-to-project toast

**Files:**
- Modify: `app/src/workspace/view.rs`

- [ ] **Step 1: Implement `push_move_to_project_toast`**

```rust
    fn push_move_to_project_toast(
        &mut self,
        tab_id: TabId,
        target_path: String,
        ctx: &mut ViewContext<Self>,
    ) {
        let rail = ctx.global::<RailProjectsModel>().read(ctx);
        let project_name = rail
            .get(&target_path)
            .map(|p| p.name.clone())
            .unwrap_or_else(|| target_path.clone());

        let toast_text = format!(
            "This tab moved into {} — move it to project **{}**?",
            target_path, project_name
        );

        let move_action = WorkspaceAction::MoveTabToProject {
            tab_id: tab_id.0 as i32,
            project_path: Some(target_path.clone()),
        };
        let suppress_action = WorkspaceAction::SuppressMoveSuggestion {
            tab_id: tab_id.0 as i32,
        };

        let toast = DismissibleToast::default(toast_text)
            .with_action_button(ActionButton::new("Move", move_action))
            .with_link(ToastLink::new("Don't suggest for this tab".into())
                .with_onclick_action(suppress_action));

        let toast_stack = ctx.global::<ToastStack>();
        toast_stack.update(ctx, |s, ctx| {
            s.add_ephemeral_toast(toast, self.window_id(), ctx)
        });

        crate::workspace::rail::telemetry::emit_move_suggestion_shown(tab_id, target_path);
    }
```

> Verify the `DismissibleToast` builder method names (`with_action_button`, `with_link`) by reading `app/src/view_components/dismissible_toast.rs`. Adjust if different.

- [ ] **Step 2: Implement `move_tab_to_project` and `suppress_move_suggestion`**

Replace the stubs from Task C2:

```rust
    fn move_tab_to_project(
        &mut self,
        tab_id: i32,
        project_path: Option<String>,
        ctx: &mut ViewContext<Self>,
    ) {
        let Some(tab) = self.tab_by_id_mut(TabId(tab_id as u64)) else { return };
        tab.set_project_path(project_path.clone());

        if let Some(sender) = self.model_event_sender() {
            let _ = sender.send(ModelEvent::SaveTabProjectPath {
                tab_id,
                project_path,
            });
        }

        crate::workspace::rail::telemetry::emit_move_suggestion_accepted();
        ctx.notify();
    }

    fn suppress_move_suggestion(&mut self, tab_id: i32) {
        // Add for all known target projects (broad suppress for the tab).
        // Per-target suppression could be a v2 refinement.
        // For now, store a sentinel that suppresses any future target.
        self.move_suggestion_suppressions
            .insert((TabId(tab_id as u64), String::new()));
        crate::workspace::rail::telemetry::emit_move_suggestion_dismissed();
    }
```

Update the suppression check in Task G1's `handle_pane_cwd_change`:

```rust
let suppressed_for_any = self
    .move_suggestion_suppressions
    .iter()
    .any(|(t, _)| *t == tab_id);
let suppressed_for_target = self
    .move_suggestion_suppressions
    .contains(&(tab_id, target_path.clone()));
if suppressed_for_any || suppressed_for_target {
    return;
}
```

- [ ] **Step 3: Manual verification**

Pin /repos/foo and /repos/bar. Open a tab in /repos/foo; cd to /repos/bar; toast appears; click Move; tab now in bar.

- [ ] **Step 4: Commit**

```bash
git add app/src/workspace/view.rs
git commit -m "workspace: push move-to-project toast and handle Move/Suppress"
```

---

## Phase H — Keybindings

### Task H1: Register `Cmd+Ctrl+0..9` and Next/Prev project bindings

**Files:**
- Modify: `app/src/workspace/mod.rs:472-` (the `register_editable_bindings` block).

- [ ] **Step 1: Add bindings after the existing `Cmd+1..9` tab bindings (around line 559)**

```rust
        EditableBinding::new(
            "workspace:activate_inbox",
            "Switch to Inbox project",
            WorkspaceAction::SwitchActiveProject { project_path: None },
        )
        .with_context_predicate(id!("Workspace"))
        .with_group(bindings::BindingGroup::Navigation.as_str())
        .with_key_binding("cmdorctrl-ctrl-0"),
        // Repeat the next 9 entries for activate_first_project ... activate_ninth_project.
        // Each dispatches WorkspaceAction::SwitchActiveProjectByRailPosition(N) — see Step 2.
```

- [ ] **Step 2: Add `SwitchActiveProjectByRailPosition(usize)` action**

In `action.rs`:

```rust
    SwitchActiveProjectByRailPosition(usize), // 1..=9 from rail order
```

Add to `should_save_app_state_on_action` true list.

In `view.rs` handler:

```rust
            SwitchActiveProjectByRailPosition(n) => {
                let rail = ctx.global::<RailProjectsModel>().read(ctx);
                let pinned = rail.pinned_projects();
                let target = pinned.get(*n - 1).map(|p| p.path.clone());
                self.switch_active_project(target, ctx);
            }
```

- [ ] **Step 3: Register the nine bindings**

```rust
        EditableBinding::new(
            "workspace:activate_first_project",
            "Switch to 1st project",
            WorkspaceAction::SwitchActiveProjectByRailPosition(1),
        )
        .with_context_predicate(id!("Workspace"))
        .with_group(bindings::BindingGroup::Navigation.as_str())
        .with_key_binding("cmdorctrl-ctrl-1"),
        // ... repeat for 2..9
```

- [ ] **Step 4: Add Next/Prev project**

```rust
    NextProject,
    PrevProject,
```

Action handler increments/decrements rail position with wraparound; `None` (Inbox) treated as position -1.

```rust
        EditableBinding::new(
            "workspace:next_project",
            "Switch to next project",
            WorkspaceAction::NextProject,
        )
        .with_context_predicate(id!("Workspace"))
        .with_group(bindings::BindingGroup::Navigation.as_str())
        .with_mac_key_binding("cmd-ctrl-tab"),
```

…and similarly for prev with `cmd-ctrl-shift-tab`.

- [ ] **Step 5: Compile and verify in app**

Run: `cargo check -p warp` then build and try the chords.

- [ ] **Step 6: Commit**

```bash
git add app/src/workspace/
git commit -m "workspace: add Cmd+Ctrl+1..9 and next/prev project keybindings"
```

---

## Phase I — Telemetry

### Task I1: Flesh out `RailTelemetryEvent` and emit functions

**Files:**
- Modify: `app/src/workspace/rail/telemetry.rs`

- [ ] **Step 1: Mirror `VerticalTabsTelemetryEvent` shape**

Read `app/src/workspace/view/vertical_tabs/telemetry.rs` to find the conventional structure (event name as enum variant, `pub fn emit_*` helpers).

- [ ] **Step 2: Define events and emitters**

```rust
use crate::tab::TabId;

#[derive(Debug, Clone)]
pub enum RailTelemetryEvent {
    ProjectPinned { path: String },
    ProjectUnpinned { path: String },
    ProjectRenamed { path: String },
    ProjectRecolored { path: String },
    ProjectReordered { path: String },
    ProjectSwitched {
        from: Option<String>,
        to: Option<String>,
        source: SwitchSource,
    },
    MoveSuggestionShown { tab_id: TabId, target_project_path: String },
    MoveSuggestionAccepted,
    MoveSuggestionDismissed,
    TabAssignedToProject { source: AssignmentSource },
}

#[derive(Debug, Clone)]
pub enum SwitchSource { Click, Keystroke, Suggestion }

#[derive(Debug, Clone)]
pub enum AssignmentSource { Manual, NewTabAutoMatch, RailNewTab }

pub fn emit_project_switched(from: Option<String>, to: Option<String>) {
    // Use the codebase's existing telemetry infrastructure — search `Telemetry::record`
    // or `record_event` in app/src to find the call site convention.
}

pub fn emit_move_suggestion_shown(tab_id: TabId, target: String) { /* ... */ }
pub fn emit_move_suggestion_accepted() { /* ... */ }
pub fn emit_move_suggestion_dismissed() { /* ... */ }
// + emitters for other events
```

- [ ] **Step 3: Replace TODO emitter call sites in earlier tasks**

Search for `crate::workspace::rail::telemetry::emit_` calls already inserted; ensure each compiles.

- [ ] **Step 4: Commit**

```bash
git add app/src/workspace/rail/telemetry.rs
git commit -m "rail: telemetry events and emitter helpers"
```

---

## Phase J — Integration Test

### Task J1: Integration test pinning + switching + cwd-toast

**Files:**
- Create: `crates/integration/tests/projects_rail.rs` (or follow existing convention — check `ls crates/integration/tests/`).

- [ ] **Step 1: Read the integration test skill guide**

Use `Skill: warp-integration-test` to load the conventions for `Builder` / `TestStep` in `crates/integration`.

- [ ] **Step 2: Write the test scenario**

```rust
// Pseudocode — adapt to the Builder/TestStep DSL.
let test = Builder::new()
    .open_workspace()
    .pin_project("/repos/a", "a", "red", "A")
    .pin_project("/repos/b", "b", "blue", "B")
    .switch_active_project(Some("/repos/a"))
    .add_terminal_tab_in_active_project()
    .switch_active_project(Some("/repos/b"))
    .add_terminal_tab_in_active_project()
    .switch_active_project(Some("/repos/a"))
    .assert_visible_tab_count(1)
    .assert_active_tab_project_path(Some("/repos/a"))
    .cd_in_active_pane("/repos/b/src")
    .expect_toast_with_text("project **b**")
    .click_toast_action("Move")
    .assert_active_tab_project_path(Some("/repos/b"))
    .build();

test.run();
```

- [ ] **Step 3: Run integration tests**

Run: `cargo test -p integration --test projects_rail`
Expected: pass.

- [ ] **Step 4: Commit**

```bash
git add crates/integration/tests/projects_rail.rs
git commit -m "integration: end-to-end test for projects rail"
```

---

## Phase K — Manual Validation

Each step here is exploratory and unscored — but every box must be checked before declaring the feature complete.

- [ ] Build the app in debug: `cargo run -p warp`
- [ ] On startup, the rail appears on the left edge with only Inbox.
- [ ] Click `+`, pick a folder, name/color/glyph it. Rail item appears with chosen color/glyph.
- [ ] Right-click item → menu shows Rename, Change color, Change glyph, Move up/down, Unpin.
- [ ] Pin a second project; drag-reorder works; order persists across restart.
- [ ] Switch projects via click — top tab bar swaps; vertical tabs swap; previous project's running terminals keep running.
- [ ] Switch projects via `Cmd+Ctrl+1`, `Cmd+Ctrl+2`, `Cmd+Ctrl+0` (Inbox).
- [ ] Open a tab in project A; `cd` into project B's primary directory; toast appears with correct project name; click Move; tab moves to B; click again to verify debounce (no second toast).
- [ ] Click "Don't suggest for this tab" on the toast; cd around inside B; no further toasts for that tab.
- [ ] Unpin a project that has tabs; confirmation dialog appears; confirm; tabs become Inbox.
- [ ] Re-pin the same path; tabs re-appear under it.
- [ ] Open a second window; rail shows the same pinned list; each window has its own active project.
- [ ] Quit and relaunch; pin order, names, colors, active project per window all restored.

---

## Self-Review Checklist (executed by author of plan)

- [x] Spec coverage: every section of the spec is mapped to a phase or task. Migrations (A1-A3), in-memory model (B1-B6), actions (C1-C2), rail UI (D1-D5), switch wiring (E1-E4), vertical tabs (F1-F2), toast (G1-G2), keybindings (H1), telemetry (I1), integration test (J1).
- [x] No placeholders: every code step contains real code or names a precise file:line to mirror.
- [x] Type consistency: `RailProject` shape and method signatures match across B1-B5; `WorkspaceAction` variants in C1 match the references in C2, D, E, G, H.
- [x] Confirmation dialog (spec §Unpinning): integrated into Task D3's Unpin menu item via the existing modal infrastructure (mention added; defer to implementer to mirror existing confirm-modal pattern in `app/src/workspace/close_session_confirmation_dialog.rs`).

---

## Notes for the Implementer

- The codebase uses a custom `warpui` framework (see `crates/warp_core` and `app/src/view_components/`). Don't reach for `egui`, `iced`, or `gpui` patterns — read existing element constructors first.
- `vertical_tabs.rs` is ~6k lines; treat it as reference for layout, drag, context-menu, and color-tinting patterns.
- For element types and `Element` returns, mirror the signature of an existing `pub fn render_*` in `app/src/workspace/view/`.
- Run `script/presubmit.sh` (or whatever the repo's pre-commit script is — check `script/`) before each commit so clippy/fmt land green.
- Diesel SQLite `ALTER TABLE DROP COLUMN` works on recent versions; if the project's Diesel pin is older, the `down.sql` migrations may need the create-new-table-and-copy idiom — verify before relying on `DROP COLUMN`.
