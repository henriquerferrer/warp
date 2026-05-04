//! Telemetry events for the projects rail.
//!
//! Phase I scope: define the event surface and emit calls from the rail flows.
//! The dispatch backend is intentionally a `log::debug!` placeholder; the
//! macro-based `send_telemetry_from_ctx!` path requires a `TelemetryContextModel`
//! singleton that the rail's unit tests don't register, and threading a context
//! through `emit` would force every callsite (including the `RailProjectsModel`
//! mutators on `ModelContext`) to plumb extra arguments. The events themselves
//! are the contract; wiring them through to Rudderstack is plumbing for a
//! later phase.

/// Where a `ProjectSwitched` event was triggered from.
#[derive(Debug, Clone, Copy)]
pub enum SwitchSource {
    /// User clicked a rail tile.
    Click,
    /// User hit a keybinding (e.g. `SwitchActiveProjectByRailPosition`,
    /// `NextProject`, `PrevProject`).
    Keystroke,
    /// User accepted the "move to project" toast triggered by a cwd change.
    Suggestion,
}

/// How a tab ended up tagged with a project path.
#[derive(Debug, Clone, Copy)]
pub enum AssignmentSource {
    /// User explicitly moved a tab to a project (e.g. `MoveTabToProject`
    /// dispatched from the toast or a context menu).
    Manual,
    /// A new tab inherited the project tag from a cwd that matched a pinned
    /// project's primary directory.
    NewTabAutoMatch,
    /// A new tab was opened from the rail itself with a known active project.
    RailNewTab,
}

#[derive(Debug, Clone)]
pub enum RailTelemetryEvent {
    ProjectPinned {
        path: String,
    },
    ProjectUnpinned {
        path: String,
    },
    ProjectRenamed {
        path: String,
    },
    ProjectRecolored {
        path: String,
    },
    ProjectGlyphChanged {
        path: String,
    },
    ProjectReordered {
        path: String,
    },
    ProjectSwitched {
        from: Option<String>,
        to: Option<String>,
        source: SwitchSource,
    },
    MoveSuggestionShown {
        tab_id: i32,
        target_project_path: String,
    },
    MoveSuggestionAccepted,
    MoveSuggestionDismissed,
    TabAssignedToProject {
        source: AssignmentSource,
    },
}

/// Emit a rail telemetry event. Currently routes through `log::debug!` —
/// see the module docstring for why we don't go through `send_telemetry_*!`
/// here. The Rudderstack wiring can be added in a follow-up without changing
/// callsites.
pub fn emit(event: RailTelemetryEvent) {
    log::debug!("rail telemetry: {event:?}");
}
