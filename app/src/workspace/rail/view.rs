//! Rendering for the projects rail (Task D1).
//!
//! The rail is a 42px-wide vertical column on the left edge of the workspace
//! window. It contains:
//!   * a fixed Inbox item at the top,
//!   * pinned project items in `rail_position` order,
//!   * a `+` button at the bottom (no-op until D5).
//!
//! Click handlers dispatch `WorkspaceAction::SwitchActiveProject`.
//! Right-click opens a context menu (Task D3). Pinned project items are
//! drag sources and `DropTarget`s sit between rows so that dropping
//! dispatches `WorkspaceAction::ReorderProject` (Task D4). The Inbox row
//! and the `+` button are neither drag sources nor drop targets.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use pathfinder_color::ColorU;
use pathfinder_geometry::vector::{vec2f, Vector2F};
use warp_core::ui::color::hex_color::coloru_from_hex_string;
use warp_core::ui::theme::color::internal_colors;
use warp_core::ui::theme::{Fill as ThemeFill, WarpTheme};
use warpui::elements::{
    AcceptedByDropTarget, Border, ChildAnchor, ConstrainedBox, Container, CornerRadius,
    CrossAxisAlignment, DragAxis, Draggable, DraggableState, DropTarget, DropTargetData, Element,
    Empty, Flex, Hoverable, MainAxisSize, MouseStateHandle, Padding, ParentAnchor, ParentElement,
    Radius, Text,
};
use warpui::platform::Cursor;
use warpui::prelude::Align;
use warpui::AppContext;
use warpui::SingletonEntity;

use crate::appearance::Appearance;
use crate::workspace::action::WorkspaceAction;
use crate::workspace::rail::{RailProject, RailProjectsModel};
use crate::workspace::view::Workspace;

/// Total horizontal footprint of the rail. Fixed; not resizable in D1.
const RAIL_WIDTH: f32 = 48.;
/// Size of each rail item's tile (the rounded square that holds the glyph).
const RAIL_ITEM_SIZE: f32 = 32.;
/// Padding from the top/bottom of the rail to the first/last item.
const RAIL_VERTICAL_PADDING: f32 = 8.;
/// Vertical spacing between rail tiles. Drop-target gaps (only present
/// between items when a drag is in flight) layer on top of this spacing.
const RAIL_ITEM_VERTICAL_SPACING: f32 = 4.;
/// Corner radius for rail item tiles.
const RAIL_ITEM_RADIUS: f32 = 8.;
/// Width of the leading accent bar shown on the active item.
const RAIL_ACCENT_BAR_WIDTH: f32 = 3.;
/// Height of the leading accent bar (slightly shorter than the tile so it
/// reads as an indicator rather than a full edge).
const RAIL_ACCENT_BAR_HEIGHT: f32 = 20.;
/// Horizontal gap between the leading accent bar (or its placeholder) and
/// the tile.
const RAIL_ACCENT_BAR_GAP: f32 = 3.;
/// Font size used for the single-character glyph centered in each tile.
const RAIL_GLYPH_FONT_SIZE: f32 = 15.;
/// Opacity (0-100) applied to the tinted tile background of an inactive item.
const RAIL_INACTIVE_TILE_OPACITY: u8 = 35;
/// Opacity applied to the tinted tile background of the active item.
const RAIL_ACTIVE_TILE_OPACITY: u8 = 90;
/// Opacity applied when an inactive tile is hovered. Wide gap from inactive
/// (35) so the hover state is visually unambiguous on its own.
const RAIL_HOVER_TILE_OPACITY: u8 = 75;
/// Fallback color used when a project's `color` string fails to parse.
const RAIL_FALLBACK_COLOR: ColorU = ColorU {
    r: 154,
    g: 160,
    b: 166,
    a: 255,
};
/// Neutral grey used for the Inbox tile (no project color).
const RAIL_INBOX_COLOR: ColorU = ColorU {
    r: 154,
    g: 160,
    b: 166,
    a: 255,
};
/// Height of the invisible drop-target gap rendered between rail items. Tall
/// enough that the user can land a drag in it even with a small drag axis,
/// short enough that it doesn't shift the visible rail layout away from D1.
const RAIL_DROP_TARGET_HEIGHT: f32 = 6.;
/// Thickness of the highlight bar drawn inside the active drop target.
const RAIL_DROP_INDICATOR_HEIGHT: f32 = 2.;
/// Horizontal inset of the highlight bar from the rail's edges.
const RAIL_DROP_INDICATOR_INSET: f32 = 4.;
/// Threshold (pixels) that the mouse must move before a drag begins. Tighter
/// than warpui's default 5px so the rail doesn't feel "sticky" — pinned
/// items are small targets with no other left-mouse semantics besides click.
const RAIL_DRAG_THRESHOLD: f32 = 4.;
/// Translucent overlay applied to a project's tile while it is being dragged
/// so the user can tell which item the dragged ghost represents.
const RAIL_DRAGGING_TILE_OPACITY: u8 = 25;

/// Drop-target payload for the projects rail (Task D4). Each `DropTarget`
/// wraps a thin row between (or above/below) pinned items; on drop, the
/// dragged project is reordered to `insertion_index`.
///
/// `RailProjectsModel::reorder` clamps `new_position` so any out-of-range
/// index is safe; the rail still emits in-range values by construction.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RailDropTargetData {
    pub insertion_index: usize,
}

impl DropTargetData for RailDropTargetData {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

/// Sentinel key used in [`RailViewState`]'s per-tile hover-state maps for
/// the Inbox row. Pinned project tiles use their absolute filesystem path
/// (always non-empty), so the empty string never collides.
const INBOX_TILE_KEY: &str = "";

/// Per-workspace transient state for the rail's drag-to-reorder behavior
/// and per-tile hover state (Task D4). Owned by `Workspace` and
/// read/updated by the rail renderer and its drag/hover callbacks.
///
/// Held in interior-mutability containers because:
///   * `Draggable` callbacks receive `&AppContext` (not `&mut Workspace`),
///     so the `on_drag` handler updates `hover_index` directly via a `Cell`
///     without needing a dedicated `WorkspaceAction`.
///   * `DraggableState` and `MouseStateHandle` must both be stable across
///     re-renders so the in-flight drag mouse position and the per-tile
///     hover state survive each `notify()`. We cache one of each per
///     project path in `RefCell<HashMap>`s. Stale entries are pruned at
///     render time.
///
/// Hover-state persistence is load-bearing for the visible hover effect:
/// `MouseStateHandle = Arc<Mutex<MouseState>>`, so a freshly defaulted
/// handle starts un-hovered. Without caching across renders, every
/// `ctx.notify()` (which `Hoverable` fires when the mouse enters/leaves)
/// would re-create the handle and snap the state back, leaving hover
/// effectively invisible.
#[derive(Default)]
pub struct RailViewState {
    drag_states: RefCell<HashMap<String, DraggableState>>,
    tile_hover_states: RefCell<HashMap<String, MouseStateHandle>>,
    tooltip_hover_states: RefCell<HashMap<String, MouseStateHandle>>,
    plus_button_hover_state: MouseStateHandle,
    hover_index: Rc<Cell<Option<usize>>>,
}

impl RailViewState {
    /// Get-or-create the persistent `DraggableState` for the given project
    /// path. Cleared lazily by `prune_per_project_state`.
    fn drag_state_for(&self, path: &str) -> DraggableState {
        let mut map = self.drag_states.borrow_mut();
        map.entry(path.to_string()).or_default().clone()
    }

    /// Get-or-create the persistent tile-hover `MouseStateHandle` keyed by
    /// `key`. Use [`INBOX_TILE_KEY`] for the Inbox row; use a project's
    /// `path` for pinned tiles. Cleared lazily for project keys by
    /// `prune_per_project_state`; the Inbox entry persists for the
    /// workspace's lifetime.
    fn tile_hover_state(&self, key: &str) -> MouseStateHandle {
        let mut map = self.tile_hover_states.borrow_mut();
        map.entry(key.to_string()).or_default().clone()
    }

    /// Same shape as `tile_hover_state` but for the *separate* hover state
    /// driving the per-tile tooltip overlay. Distinct so the tooltip's
    /// hover-state delays don't leak into the tile's own hover styling.
    fn tooltip_hover_state(&self, key: &str) -> MouseStateHandle {
        let mut map = self.tooltip_hover_states.borrow_mut();
        map.entry(key.to_string()).or_default().clone()
    }

    /// Persistent hover state for the trailing `+` button. There's only
    /// one of these so it lives directly on the struct.
    fn plus_button_hover_state(&self) -> MouseStateHandle {
        self.plus_button_hover_state.clone()
    }

    /// Drop cached per-project state (drag, tile-hover, tooltip-hover) for
    /// projects whose paths are no longer in `keep`. The Inbox tile's
    /// hover entry is preserved.
    fn prune_per_project_state(&self, keep: &[String]) {
        let retain = |k: &String| keep.iter().any(|p| p == k);
        self.drag_states.borrow_mut().retain(|k, _| retain(k));
        self.tile_hover_states
            .borrow_mut()
            .retain(|k, _| k == INBOX_TILE_KEY || retain(k));
        self.tooltip_hover_states
            .borrow_mut()
            .retain(|k, _| k == INBOX_TILE_KEY || retain(k));
    }

    fn hover_index(&self) -> Option<usize> {
        self.hover_index.get()
    }

    fn hover_index_handle(&self) -> Rc<Cell<Option<usize>>> {
        self.hover_index.clone()
    }

    /// True if any cached `DraggableState` reports an active drag. Used to
    /// reveal drop-target gaps only while a drag is in flight.
    fn any_dragging(&self) -> bool {
        self.drag_states
            .borrow()
            .values()
            .any(|s| s.is_dragging())
    }
}

/// Entry point for rendering the projects rail. Mounted to the LEFT of
/// `left_panel` in the workspace's main row.
pub fn render_rail(workspace: &Workspace, app: &AppContext) -> Box<dyn Element> {
    let appearance = Appearance::as_ref(app);
    let theme = appearance.theme();
    let pinned: Vec<RailProject> = RailProjectsModel::as_ref(app).pinned_projects();
    let active = workspace.active_project_path();
    let rail_state = workspace.rail_view_state();

    // Drop cached per-project state (drag, tile-hover, tooltip-hover) for
    // any project that has been unpinned since the last render so the
    // maps don't grow without bound.
    let pinned_paths: Vec<String> = pinned.iter().map(|p| p.path.clone()).collect();
    rail_state.prune_per_project_state(&pinned_paths);

    let hover_index = rail_state.hover_index();
    let any_dragging = rail_state.any_dragging();

    let mut column = Flex::column()
        .with_main_axis_size(MainAxisSize::Max)
        .with_cross_axis_alignment(CrossAxisAlignment::Center)
        .with_spacing(RAIL_ITEM_VERTICAL_SPACING);

    // Inbox is always the first item and represents the "no active project"
    // state. Clicking dispatches SwitchActiveProject { project_path: None }.
    // Inbox is NOT a drag source and NOT a drop target (Task D4): items
    // can't be reordered above the Inbox row.
    let inbox_count = workspace.tab_count_for_project(None);
    column = column.with_child(render_rail_item(
        RailItemKind::Inbox,
        active.is_none(),
        inbox_count,
        rail_state,
        appearance,
        theme,
    ));

    // The first drop target — index 0 — sits between Inbox and the first
    // pinned item. Subsequent drop targets sit between consecutive pinned
    // items, and one final drop target sits below the last pinned item
    // (insertion_index == pinned.len()).
    column = column.with_child(render_drop_target_gap(
        0,
        any_dragging,
        hover_index == Some(0),
        theme,
    ));

    for (i, project) in pinned.into_iter().enumerate() {
        let is_active = active == Some(project.path.as_str());
        let count = workspace.tab_count_for_project(Some(project.path.as_str()));
        column = column.with_child(render_rail_item(
            RailItemKind::Project(project),
            is_active,
            count,
            rail_state,
            appearance,
            theme,
        ));
        // Drop target after this row.
        let next_index = i + 1;
        column = column.with_child(render_drop_target_gap(
            next_index,
            any_dragging,
            hover_index == Some(next_index),
            theme,
        ));
    }

    column = column.with_child(render_plus_button(rail_state, appearance, theme));

    let rail_inner = Container::new(column.finish())
        .with_padding(
            Padding::uniform(0.)
                .with_top(RAIL_VERTICAL_PADDING)
                .with_bottom(RAIL_VERTICAL_PADDING),
        )
        .with_background(internal_colors::fg_overlay_1(theme))
        .finish();

    // Fix the rail at exactly RAIL_WIDTH so it can't grow when its children
    // ask for more space. Mirrors the `ConstrainedBox::new(...).with_width(...)`
    // pattern used elsewhere (e.g. vertical_tabs::render_settings_popup).
    warpui::elements::ConstrainedBox::new(rail_inner)
        .with_width(RAIL_WIDTH)
        .finish()
}

/// Either the fixed Inbox entry or one pinned project.
enum RailItemKind {
    Inbox,
    Project(RailProject),
}

/// Render a single tile (Inbox or pinned project). The tile is laid out in a
/// `Flex::row` with a leading [accent bar | spacer] of fixed width, so active
/// vs inactive rows occupy the same horizontal extent and the tile column
/// never shifts when activation changes.
///
/// Project rows are wrapped in a `Draggable` (Task D4); Inbox rows are not.
fn render_rail_item(
    kind: RailItemKind,
    is_active: bool,
    tab_count: usize,
    rail_state: &RailViewState,
    appearance: &Appearance,
    theme: &WarpTheme,
) -> Box<dyn Element> {
    // `right_click_path` is `Some(path)` for project rows and `None` for
    // Inbox; Inbox has no editable state, so no context menu (Task D3).
    let (glyph, color, action, project_path, tooltip_name) = match &kind {
        RailItemKind::Inbox => (
            // ASCII fallback: Unicode Inbox/tray glyphs aren't reliably
            // present in the bundled UI font. A solid square reads as a
            // neutral "all" indicator and renders consistently.
            "■".to_string(),
            RAIL_INBOX_COLOR,
            WorkspaceAction::SwitchActiveProject { project_path: None },
            None,
            "Inbox".to_string(),
        ),
        RailItemKind::Project(project) => {
            let color = parse_project_color(&project.color);
            // Glyph is persisted as a String. Render the first character (the
            // pin dialog enforces a single character; defensive against bad
            // persistence). Empty falls back to '?'.
            let glyph = project
                .glyph
                .chars()
                .next()
                .map(|c| c.to_string())
                .unwrap_or_else(|| "?".to_string());
            (
                glyph,
                color,
                WorkspaceAction::SwitchActiveProject {
                    project_path: Some(project.path.clone()),
                },
                Some(project.path.clone()),
                project.name.clone(),
            )
        }
    };

    // Tooltip text shown on hover: "<name> (<N> tab[s])". Mirrors the inline
    // single-line style used by other rail-adjacent tooltips (e.g. the
    // vertical-tabs settings button).
    let tooltip_label = if tab_count == 1 {
        format!("{tooltip_name} (1 tab)")
    } else {
        format!("{tooltip_name} ({tab_count} tabs)")
    };

    let font_family = appearance.ui_font_family();
    let main_text = theme.main_text_color(theme.background());

    // For project rows, query the persistent drag state up front so we can
    // dim the source tile while a drag is in flight. Inbox rows aren't
    // draggable so this stays `false`.
    let is_dragging = match &project_path {
        Some(path) => rail_state.drag_state_for(path).is_dragging(),
        None => false,
    };

    // Hoverable owns the tile and the click handler. The accent bar is laid
    // out as a separate element next to the tile inside a Flex::row so its
    // 2px width does not shift the tile.
    //
    // The mouse state MUST be the persistent one cached in `RailViewState`
    // — `MouseStateHandle::default()` would create a fresh `Arc<Mutex<…>>`
    // each render, snapping the hover state back to "not hovered" before
    // the user could see any visual change.
    let tile_key = project_path.as_deref().unwrap_or(INBOX_TILE_KEY);
    let mouse_state = rail_state.tile_hover_state(tile_key);
    let glyph_for_closure = glyph.clone();
    let mut tile_builder = Hoverable::new(mouse_state, move |hover| {
        let tile_opacity = if is_dragging {
            // Dim the source so the user can tell the dragged ghost
            // corresponds to this row.
            RAIL_DRAGGING_TILE_OPACITY
        } else if is_active {
            RAIL_ACTIVE_TILE_OPACITY
        } else if hover.is_hovered() {
            RAIL_HOVER_TILE_OPACITY
        } else {
            RAIL_INACTIVE_TILE_OPACITY
        };
        let tile_bg = ThemeFill::Solid(with_alpha_pct(color, tile_opacity));

        let glyph_color: ColorU = if is_active || hover.is_hovered() {
            // Active/hovered: full-strength foreground.
            main_text.into()
        } else {
            // Inactive: ~70% glyph alpha — muted but still legible against
            // the slightly darker tinted tile background.
            with_alpha_pct(main_text.into(), 70)
        };

        let glyph_element = Text::new_inline(
            glyph_for_closure.clone(),
            font_family,
            RAIL_GLYPH_FONT_SIZE,
        )
        .with_color(glyph_color)
        .finish();

        let tile_inner = ConstrainedBox::new(Align::new(glyph_element).finish())
            .with_width(RAIL_ITEM_SIZE)
            .with_height(RAIL_ITEM_SIZE)
            .finish();

        Container::new(tile_inner)
            .with_background(tile_bg)
            .with_corner_radius(CornerRadius::with_all(Radius::Pixels(RAIL_ITEM_RADIUS)))
            .finish()
    })
    .on_mouse_down(move |ctx, _, _| {
        ctx.dispatch_typed_action(action.clone());
    })
    .with_cursor(Cursor::PointingHand);

    // Right-click opens the rail context menu (Task D3). Inbox rows pass
    // `None` and skip this binding — Inbox has no editable state.
    if let Some(path) = &project_path {
        let path = path.clone();
        tile_builder = tile_builder.on_right_click(move |ctx, _, position: Vector2F| {
            ctx.dispatch_typed_action(WorkspaceAction::ToggleRailContextMenu {
                path: path.clone(),
                position,
            });
        });
    }

    let tile = tile_builder.finish();

    // Attach a hover tooltip showing the project name and tab count. Uses
    // its own persistent `MouseStateHandle` (separate from the tile's, so
    // the tooltip's hover-in delay can't bleed into the tile's hover
    // styling). Same persistence reason as the tile mouse state — without
    // caching, tooltip hover never engages.
    let tile = appearance.ui_builder().overlay_tool_tip_on_element(
        tooltip_label,
        rail_state.tooltip_hover_state(tile_key),
        tile,
        ParentAnchor::MiddleRight,
        ChildAnchor::MiddleLeft,
        vec2f(6., 0.),
    );

    let row = if is_active {
        // Compose the accent bar + tile in a Stack so the bar overlays at
        // the leading edge without taking horizontal space (which would
        // misalign tiles vs inactive rows). The bar is left-aligned via a
        // Flex::row of [bar, spacer], stacked under the tile.
        let accent_bar = ConstrainedBox::new(
            Container::new(Empty::new().finish())
                .with_background(ThemeFill::Solid(theme.accent().into()))
                .with_corner_radius(CornerRadius::with_all(Radius::Pixels(
                    RAIL_ACCENT_BAR_WIDTH / 2.,
                )))
                .finish(),
        )
        .with_width(RAIL_ACCENT_BAR_WIDTH)
        .with_height(RAIL_ACCENT_BAR_HEIGHT)
        .finish();

        // Place the bar on the left edge, the tile (centered) takes the
        // remaining space. Using a row keeps everything in normal flow.
        Flex::row()
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_spacing(RAIL_ACCENT_BAR_GAP)
            .with_child(accent_bar)
            .with_child(tile)
            .finish()
    } else {
        // Inactive rows reserve the same leading space (bar width + spacing)
        // so the tile column doesn't shift when activation changes.
        let spacer = ConstrainedBox::new(Empty::new().finish())
            .with_width(RAIL_ACCENT_BAR_WIDTH)
            .with_height(RAIL_ACCENT_BAR_HEIGHT)
            .finish();
        Flex::row()
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_spacing(RAIL_ACCENT_BAR_GAP)
            .with_child(spacer)
            .with_child(tile)
            .finish()
    };

    // Project rows are draggable; Inbox is not. Inbox is the global "all
    // tabs" view and never participates in rail ordering.
    let Some(path) = project_path else {
        return row;
    };
    wrap_project_row_with_drag(row, path, rail_state)
}

/// Wrap a rendered project row in a `Draggable` that tracks the drag state
/// in `rail_state`, updates the hover-target index on drag, and dispatches
/// `WorkspaceAction::ReorderProject` on drop.
///
/// The `Draggable` only accepts `RailDropTargetData`, so dragging over a
/// vertical-tabs `DropTarget` (or any other unrelated target) does not
/// trigger a reorder, and dropping outside any rail target is a no-op.
fn wrap_project_row_with_drag(
    row: Box<dyn Element>,
    path: String,
    rail_state: &RailViewState,
) -> Box<dyn Element> {
    let drag_state = rail_state.drag_state_for(&path);
    let hover_index = rail_state.hover_index_handle();
    let path_for_drop = path.clone();

    // `is_accepted_by_drop_target_handler` is consulted both when computing
    // the drop target during `on_drag` and when computing it on `on_drop`.
    // Restricting it to `RailDropTargetData` means dragging a rail item
    // over a tab-bar drop target is silently ignored, which is the desired
    // behavior — we don't want to "drop" a project onto a tab.
    Draggable::new(drag_state, row)
        .with_drag_axis(DragAxis::VerticalOnly)
        .with_drag_threshold(RAIL_DRAG_THRESHOLD)
        .with_accepted_by_drop_target_fn(|data, _| {
            if data.as_any().is::<RailDropTargetData>() {
                AcceptedByDropTarget::Yes
            } else {
                AcceptedByDropTarget::No
            }
        })
        .on_drag({
            let hover_index = hover_index.clone();
            move |_, _, _, drop_target_data| {
                let next = drop_target_data
                    .and_then(|d| d.as_any().downcast_ref::<RailDropTargetData>())
                    .map(|d| d.insertion_index);
                hover_index.set(next);
            }
        })
        .on_drop(move |ctx, _, _, drop_target_data| {
            // Always clear the hover indicator, even on a cancelled drop
            // (released outside any rail drop target).
            hover_index.set(None);
            if let Some(target) = drop_target_data
                .and_then(|d| d.as_any().downcast_ref::<RailDropTargetData>())
            {
                ctx.dispatch_typed_action(WorkspaceAction::ReorderProject {
                    path: path_for_drop.clone(),
                    new_position: target.insertion_index as i32,
                });
            }
        })
        .finish()
}

/// Render an interstitial drop target between rail items. Renders to a
/// fixed `RAIL_DROP_TARGET_HEIGHT` so all gaps are reachable even when no
/// drag is in flight; while a drag is active and the target is the current
/// hover, a subtle bar is drawn inside it as a drop indicator.
fn render_drop_target_gap(
    insertion_index: usize,
    any_dragging: bool,
    is_hovered: bool,
    theme: &WarpTheme,
) -> Box<dyn Element> {
    let indicator: Box<dyn Element> = if any_dragging && is_hovered {
        let bar = Container::new(Empty::new().finish())
            .with_background(ThemeFill::Solid(theme.accent().into()))
            .with_corner_radius(CornerRadius::with_all(Radius::Pixels(
                RAIL_DROP_INDICATOR_HEIGHT / 2.,
            )))
            .finish();
        ConstrainedBox::new(bar)
            .with_height(RAIL_DROP_INDICATOR_HEIGHT)
            .finish()
    } else {
        Empty::new().finish()
    };

    let inner = Container::new(Align::new(indicator).finish())
        .with_padding(
            Padding::uniform(0.)
                .with_left(RAIL_DROP_INDICATOR_INSET)
                .with_right(RAIL_DROP_INDICATOR_INSET),
        )
        .finish();

    let sized = ConstrainedBox::new(inner)
        .with_height(RAIL_DROP_TARGET_HEIGHT)
        .finish();

    DropTarget::new(sized, RailDropTargetData { insertion_index }).finish()
}

/// Render the trailing `+` button. Clicking it dispatches
/// `WorkspaceAction::OpenPinProjectDialog { existing: None }` (Task D5),
/// which opens the "Pin a project" dialog in pin-new mode. Drawn as a
/// slightly-smaller dashed-style square that fills with a subtle overlay
/// on hover so the affordance reads as interactive without competing with
/// pinned tiles.
fn render_plus_button(
    rail_state: &RailViewState,
    appearance: &Appearance,
    theme: &WarpTheme,
) -> Box<dyn Element> {
    let border_fill_resting = internal_colors::fg_overlay_3(theme);
    let border_fill_hover = internal_colors::fg_overlay_4(theme);
    let hover_bg = internal_colors::fg_overlay_2(theme);
    let main_text = theme.main_text_color(theme.background());
    let font_family = appearance.ui_font_family();

    // Persistent across renders — same reason as the tile hover handles.
    let mouse_state = rail_state.plus_button_hover_state();
    let tile = Hoverable::new(mouse_state, move |hover| {
        let hovered = hover.is_hovered();
        let glyph_color = if hovered {
            main_text.into()
        } else {
            with_alpha_pct(main_text.into(), 70)
        };
        let plus = Text::new_inline("+".to_string(), font_family, RAIL_GLYPH_FONT_SIZE + 1.)
            .with_color(glyph_color)
            .finish();
        let inner = ConstrainedBox::new(Align::new(plus).finish())
            .with_width(RAIL_ITEM_SIZE - 4.)
            .with_height(RAIL_ITEM_SIZE - 4.)
            .finish();
        let mut tile = Container::new(inner)
            .with_border(Border::all(1.).with_border_fill(if hovered {
                border_fill_hover
            } else {
                border_fill_resting
            }))
            .with_corner_radius(CornerRadius::with_all(Radius::Pixels(RAIL_ITEM_RADIUS)));
        if hovered {
            tile = tile.with_background(hover_bg);
        }
        tile.finish()
    })
    .on_mouse_down(|ctx, _, _| {
        ctx.dispatch_typed_action(WorkspaceAction::OpenPinProjectDialog { existing: None });
    })
    .with_cursor(Cursor::PointingHand)
    .finish();

    // Match the inactive-row padding so the `+` sits visually in the same
    // column as the tiles above it.
    let spacer = ConstrainedBox::new(Empty::new().finish())
        .with_width(RAIL_ACCENT_BAR_WIDTH)
        .with_height(RAIL_ACCENT_BAR_HEIGHT)
        .finish();
    Flex::row()
        .with_cross_axis_alignment(CrossAxisAlignment::Center)
        .with_spacing(2.)
        .with_child(spacer)
        .with_child(tile)
        .finish()
}

/// Parse a project's persisted `color` field into a `ColorU`. The model
/// guarantees the column is non-NULL when pinned, but its format is
/// "whatever was passed to `pin()`" -- typically a `#rrggbb` hex string.
/// Falls back to a neutral grey on parse failure rather than panicking, since
/// rail rendering must never crash the workspace.
fn parse_project_color(s: &str) -> ColorU {
    coloru_from_hex_string(s).unwrap_or(RAIL_FALLBACK_COLOR)
}

/// Set the alpha channel of a color to `pct` percent (0..=100), preserving
/// rgb. Used to tint tile backgrounds and dim inactive glyphs.
fn with_alpha_pct(color: ColorU, pct: u8) -> ColorU {
    let pct = pct.min(100);
    let alpha = ((color.a as u32 * pct as u32) / 100) as u8;
    ColorU::new(color.r, color.g, color.b, alpha)
}

