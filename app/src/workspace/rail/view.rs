//! Rendering for the projects rail (Task D1).
//!
//! The rail is a 42px-wide vertical column on the left edge of the workspace
//! window. It contains:
//!   * a fixed Inbox item at the top,
//!   * pinned project items in `rail_position` order,
//!   * a `+` button at the bottom (no-op until D5).
//!
//! Click handlers dispatch `WorkspaceAction::SwitchActiveProject`. Tab counts,
//! context menus, drag, and the pin dialog are deferred to D2-D5.

use pathfinder_color::ColorU;
use pathfinder_geometry::vector::Vector2F;
use warp_core::ui::color::hex_color::coloru_from_hex_string;
use warp_core::ui::theme::color::internal_colors;
use warp_core::ui::theme::{Fill as ThemeFill, WarpTheme};
use warpui::elements::{
    Border, Container, CornerRadius, CrossAxisAlignment, Element, Empty, Flex, Hoverable,
    MainAxisSize, MouseStateHandle, Padding, ParentElement, Radius, Stack, Text,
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
const RAIL_WIDTH: f32 = 42.;
/// Size of each rail item's tile (the rounded square that holds the glyph).
const RAIL_ITEM_SIZE: f32 = 28.;
/// Vertical spacing between rail items (between Inbox / each pinned project / `+`).
const RAIL_ITEM_SPACING: f32 = 4.;
/// Padding from the top/bottom of the rail to the first/last item.
const RAIL_VERTICAL_PADDING: f32 = 6.;
/// Corner radius for rail item tiles.
const RAIL_ITEM_RADIUS: f32 = 6.;
/// Width of the leading accent bar shown on the active item.
const RAIL_ACCENT_BAR_WIDTH: f32 = 2.;
/// Height of the leading accent bar (slightly shorter than the tile so it
/// reads as an indicator rather than a full edge).
const RAIL_ACCENT_BAR_HEIGHT: f32 = 16.;
/// Font size used for the single-character glyph centered in each tile.
const RAIL_GLYPH_FONT_SIZE: f32 = 14.;
/// Opacity (0-100) applied to the tinted tile background of an inactive item.
const RAIL_INACTIVE_TILE_OPACITY: u8 = 35;
/// Opacity applied to the tinted tile background of the active item.
const RAIL_ACTIVE_TILE_OPACITY: u8 = 75;
/// Opacity applied when an inactive tile is hovered.
const RAIL_HOVER_TILE_OPACITY: u8 = 55;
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

/// Entry point for rendering the projects rail. Mounted to the LEFT of
/// `left_panel` in the workspace's main row.
pub fn render_rail(workspace: &Workspace, app: &AppContext) -> Box<dyn Element> {
    let appearance = Appearance::as_ref(app);
    let theme = appearance.theme();
    let pinned: Vec<RailProject> = RailProjectsModel::as_ref(app).pinned_projects();
    let active = workspace.active_project_path();

    let mut column = Flex::column()
        .with_main_axis_size(MainAxisSize::Max)
        .with_cross_axis_alignment(CrossAxisAlignment::Center)
        .with_spacing(RAIL_ITEM_SPACING);

    // Inbox is always the first item and represents the "no active project"
    // state. Clicking dispatches SwitchActiveProject { project_path: None }.
    column = column.with_child(render_rail_item(
        RailItemKind::Inbox,
        active.is_none(),
        appearance,
        theme,
    ));

    for project in pinned {
        let is_active = active == Some(project.path.as_str());
        column = column.with_child(render_rail_item(
            RailItemKind::Project(project),
            is_active,
            appearance,
            theme,
        ));
    }

    column = column.with_child(render_plus_button(appearance, theme));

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
fn render_rail_item(
    kind: RailItemKind,
    is_active: bool,
    appearance: &Appearance,
    theme: &WarpTheme,
) -> Box<dyn Element> {
    // `right_click_path` is `Some(path)` for project rows and `None` for
    // Inbox; Inbox has no editable state, so no context menu (Task D3).
    let (glyph, color, action, right_click_path) = match &kind {
        RailItemKind::Inbox => (
            // ASCII fallback: Unicode Inbox/tray glyphs aren't reliably
            // present in the bundled UI font. A solid square reads as a
            // neutral "all" indicator and renders consistently.
            "■".to_string(),
            RAIL_INBOX_COLOR,
            WorkspaceAction::SwitchActiveProject { project_path: None },
            None,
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
            )
        }
    };

    let font_family = appearance.ui_font_family();
    let main_text = theme.main_text_color(theme.background());

    // Hoverable owns the tile and the click handler. The accent bar is laid
    // out as a separate element next to the tile inside a Flex::row so its
    // 2px width does not shift the tile.
    let mouse_state = MouseStateHandle::default();
    let glyph_for_closure = glyph.clone();
    let mut tile_builder = Hoverable::new(mouse_state, move |hover| {
        let tile_opacity = if is_active {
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
            // Inactive: ~60% opacity glyph for the muted look called for in
            // the visual spec.
            with_alpha_pct(main_text.into(), 60)
        };

        let glyph_element = Text::new_inline(
            glyph_for_closure.clone(),
            font_family,
            RAIL_GLYPH_FONT_SIZE,
        )
        .with_color(glyph_color)
        .finish();

        let tile_inner = warpui::elements::ConstrainedBox::new(Align::new(glyph_element).finish())
            .with_width(RAIL_ITEM_SIZE)
            .with_height(RAIL_ITEM_SIZE)
            .finish();

        Container::new(tile_inner)
            .with_background(tile_bg)
            .with_corner_radius(CornerRadius::with_all(Radius::Pixels(RAIL_ITEM_RADIUS)))
            .finish()
    })
    .on_click(move |ctx, _, _| {
        ctx.dispatch_typed_action(action.clone());
    })
    .with_cursor(Cursor::PointingHand);

    // Right-click opens the rail context menu (Task D3). Inbox rows pass
    // `None` and skip this binding — Inbox has no editable state.
    if let Some(path) = right_click_path {
        tile_builder = tile_builder.on_right_click(move |ctx, _, position: Vector2F| {
            ctx.dispatch_typed_action(WorkspaceAction::ToggleRailContextMenu {
                path: path.clone(),
                position,
            });
        });
    }

    let tile = tile_builder.finish();

    if is_active {
        // Compose the accent bar + tile in a Stack so the bar overlays at
        // the leading edge without taking horizontal space (which would
        // misalign tiles vs inactive rows). The bar is left-aligned via a
        // Flex::row of [bar, spacer], stacked under the tile.
        let accent_bar = warpui::elements::ConstrainedBox::new(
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
            .with_spacing(2.)
            .with_child(accent_bar)
            .with_child(tile)
            .finish()
    } else {
        // Inactive rows reserve the same leading space (bar width + spacing)
        // so the tile column doesn't shift when activation changes.
        let spacer = warpui::elements::ConstrainedBox::new(Empty::new().finish())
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
}

/// Render the trailing `+` button. No-op in D1; D5 will wire it to open the
/// pin dialog. Drawn as a slightly-smaller square with a translucent border.
fn render_plus_button(appearance: &Appearance, theme: &WarpTheme) -> Box<dyn Element> {
    let border_fill = internal_colors::fg_overlay_3(theme);
    let glyph_color = with_alpha_pct(theme.main_text_color(theme.background()).into(), 70);
    let plus = Text::new_inline(
        "+".to_string(),
        appearance.ui_font_family(),
        RAIL_GLYPH_FONT_SIZE,
    )
    .with_color(glyph_color)
    .finish();

    let inner = warpui::elements::ConstrainedBox::new(Align::new(plus).finish())
        .with_width(RAIL_ITEM_SIZE - 4.)
        .with_height(RAIL_ITEM_SIZE - 4.)
        .finish();

    let tile = Container::new(inner)
        .with_border(Border::all(1.).with_border_fill(border_fill))
        .with_corner_radius(CornerRadius::with_all(Radius::Pixels(RAIL_ITEM_RADIUS)))
        .finish();

    // Match the inactive-row padding so the `+` sits visually in the same
    // column as the tiles above it.
    let spacer = warpui::elements::ConstrainedBox::new(Empty::new().finish())
        .with_width(RAIL_ACCENT_BAR_WIDTH)
        .with_height(RAIL_ACCENT_BAR_HEIGHT)
        .finish();
    let row = Flex::row()
        .with_cross_axis_alignment(CrossAxisAlignment::Center)
        .with_spacing(2.)
        .with_child(spacer)
        .with_child(tile)
        .finish();

    // Wrap in a Stack for forward-compat: D5 will replace this with a
    // Hoverable + on_click that opens the pin dialog. Until then it is
    // a no-op decorative element.
    Stack::new().with_child(row).finish()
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

