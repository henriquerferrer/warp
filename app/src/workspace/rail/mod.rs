use std::collections::BTreeMap;
use std::sync::mpsc::SyncSender;

use warpui::{Entity, ModelContext, SingletonEntity};

use crate::persistence::{model::Project, ModelEvent};

pub mod pin_dialog;
pub mod telemetry;
pub mod view;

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
        telemetry::emit(telemetry::RailTelemetryEvent::ProjectPinned { path: path.clone() });
        ctx.emit(RailProjectEvent::Pinned { path });
    }

    pub fn unpin(&mut self, path: &str, ctx: &mut ModelContext<Self>) {
        if self.pinned.remove(path).is_some() {
            self.emit_clear(path);
            telemetry::emit(telemetry::RailTelemetryEvent::ProjectUnpinned {
                path: path.to_string(),
            });
            ctx.emit(RailProjectEvent::Unpinned {
                path: path.to_string(),
            });
        }
    }

    pub fn rename(&mut self, path: &str, new_name: String, ctx: &mut ModelContext<Self>) {
        if let Some(p) = self.pinned.get_mut(path) {
            p.name = new_name;
            let snapshot = p.clone();
            self.emit_save(&snapshot);
            telemetry::emit(telemetry::RailTelemetryEvent::ProjectRenamed {
                path: path.to_string(),
            });
            ctx.emit(RailProjectEvent::Updated {
                path: path.to_string(),
            });
        }
    }

    pub fn recolor(&mut self, path: &str, new_color: String, ctx: &mut ModelContext<Self>) {
        if let Some(p) = self.pinned.get_mut(path) {
            p.color = new_color;
            let snapshot = p.clone();
            self.emit_save(&snapshot);
            telemetry::emit(telemetry::RailTelemetryEvent::ProjectRecolored {
                path: path.to_string(),
            });
            ctx.emit(RailProjectEvent::Updated {
                path: path.to_string(),
            });
        }
    }

    pub fn set_glyph(&mut self, path: &str, new_glyph: String, ctx: &mut ModelContext<Self>) {
        if let Some(p) = self.pinned.get_mut(path) {
            p.glyph = new_glyph;
            let snapshot = p.clone();
            self.emit_save(&snapshot);
            // Glyph changes ride the same `ProjectRecolored` family of cosmetic
            // mutations from a metrics standpoint. The current event surface
            // doesn't carve out a separate "glyph changed" variant; reuse
            // `ProjectRecolored` here to avoid a one-off variant just for this.
            telemetry::emit(telemetry::RailTelemetryEvent::ProjectRecolored {
                path: path.to_string(),
            });
            ctx.emit(RailProjectEvent::Updated {
                path: path.to_string(),
            });
        }
    }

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
            let snapshot = if let Some(rp) = self.pinned.get_mut(p) {
                rp.rail_position = i as i32;
                rp.clone()
            } else {
                continue;
            };
            self.emit_save(&snapshot);
        }

        telemetry::emit(telemetry::RailTelemetryEvent::ProjectReordered {
            path: path.to_string(),
        });
        ctx.emit(RailProjectEvent::Reordered);
    }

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
