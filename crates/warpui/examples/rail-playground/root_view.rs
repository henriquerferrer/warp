//! Rail rendering — playground edition.
//!
//! Tweak the constants and the per-state styling, observe the rail
//! refresh in ~5 s, then port the winning numbers to
//! `app/src/workspace/rail/view.rs`.

use warpui::color::ColorU;
use warpui::elements::{
    Align, Border, ConstrainedBox, Container, CornerRadius, CrossAxisAlignment, Element, Empty,
    Fill, Flex, Hoverable, MainAxisSize, MouseStateHandle, Padding, ParentElement, Radius, Rect,
    Stack, Text,
};
use warpui::fonts::FamilyId;
use warpui::platform::Cursor;
use warpui::SingletonEntity as _;
use warpui::{AppContext, Entity, TypedActionView, View, ViewContext};

// ── Rail constants — mirror app/src/workspace/rail/view.rs ────────────
// Edits here are isolated. Once a value looks right, copy to the real rail.

const RAIL_WIDTH: f32 = 48.;
const RAIL_ITEM_SIZE: f32 = 32.;
const RAIL_VERTICAL_PADDING: f32 = 8.;
const RAIL_ITEM_VERTICAL_SPACING: f32 = 4.;
const RAIL_ITEM_RADIUS: f32 = 8.;
const RAIL_ACCENT_BAR_WIDTH: f32 = 3.;
const RAIL_ACCENT_BAR_HEIGHT: f32 = 20.;
const RAIL_ACCENT_BAR_GAP: f32 = 3.;
const RAIL_GLYPH_FONT_SIZE: f32 = 15.;
const RAIL_INACTIVE_TILE_OPACITY: u8 = 35;
const RAIL_ACTIVE_TILE_OPACITY: u8 = 90;
const RAIL_HOVER_TILE_OPACITY: u8 = 75;

// ── Hardcoded approximations of the dark-theme tokens ─────────────────
// In the real rail these come from `internal_colors::fg_overlay_*` and
// `theme.accent()`. Using literals here keeps the playground free of
// `warp_core` deps, so it recompiles in seconds.

const RAIL_BG: ColorU = ColorU { r: 24, g: 26, b: 31, a: 255 };
const APP_BG: ColorU = ColorU { r: 17, g: 19, b: 23, a: 255 };
const FG_OVERLAY_2: ColorU = ColorU { r: 255, g: 255, b: 255, a: 18 };
const FG_OVERLAY_3: ColorU = ColorU { r: 255, g: 255, b: 255, a: 30 };
const FG_OVERLAY_4: ColorU = ColorU { r: 255, g: 255, b: 255, a: 50 };
const ACCENT: ColorU = ColorU { r: 88, g: 134, b: 255, a: 255 };
const TEXT_MAIN: ColorU = ColorU { r: 235, g: 237, b: 241, a: 255 };
const INBOX_GREY: ColorU = ColorU { r: 154, g: 160, b: 166, a: 255 };

// ── Mock data ─────────────────────────────────────────────────────────

struct MockProject {
    glyph: &'static str,
    color: ColorU,
}

const PROJECTS: &[MockProject] = &[
    MockProject { glyph: "W", color: ColorU { r: 62,  g: 99,  b: 221, a: 255 } },
    MockProject { glyph: "C", color: ColorU { r: 70,  g: 167, b: 88,  a: 255 } },
    MockProject { glyph: "M", color: ColorU { r: 142, g: 78,  b: 198, a: 255 } },
    MockProject { glyph: "I", color: ColorU { r: 247, g: 107, b: 21,  a: 255 } },
];

// Index of the "active" tile in the mock rail (Some(i) → pinned project i,
// None → Inbox). Hardcoded for now; could be lifted to `RootView` state if
// you want to click-to-activate while iterating.
const ACTIVE_INDEX: Option<usize> = Some(0);

// ── View ──────────────────────────────────────────────────────────────

pub struct RootView {
    font_family: FamilyId,
    /// Persistent hover state per tile. `Vec` indices: 0 = Inbox,
    /// 1..=PROJECTS.len() = pinned projects, last = `+` button.
    /// Same persistence trick as `RailViewState` in the real rail —
    /// `MouseStateHandle::default()` per render would snap hover back
    /// to off every frame and the effect would never visibly engage.
    tile_hover_states: Vec<MouseStateHandle>,
}

impl RootView {
    pub fn new(ctx: &mut ViewContext<Self>) -> Self {
        let font_family = warpui::fonts::Cache::handle(ctx)
            .update(ctx, |cache, _| cache.load_system_font("Helvetica").unwrap());
        // 1 inbox + N pinned + 1 plus button.
        let count = 1 + PROJECTS.len() + 1;
        let tile_hover_states = (0..count).map(|_| MouseStateHandle::default()).collect();
        RootView {
            font_family,
            tile_hover_states,
        }
    }
}

impl Entity for RootView {
    type Event = ();
}

impl TypedActionView for RootView {
    type Action = ();
}

impl View for RootView {
    fn ui_name() -> &'static str {
        "RootView"
    }

    fn render(&self, _: &AppContext) -> Box<dyn Element> {
        // Rail column on the left, explanatory legend filling the rest.
        let rail = self.render_rail();
        let legend = self.render_legend();

        let row = Flex::row()
            .with_main_axis_size(MainAxisSize::Max)
            .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
            .with_child(rail)
            .with_child(legend)
            .finish();

        Stack::new()
            .with_child(Rect::new().with_background_color(APP_BG).finish())
            .with_child(row)
            .finish()
    }
}

impl RootView {
    fn render_rail(&self) -> Box<dyn Element> {
        let mut column = Flex::column()
            .with_main_axis_size(MainAxisSize::Max)
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_spacing(RAIL_ITEM_VERTICAL_SPACING);

        // Inbox
        let inbox_active = ACTIVE_INDEX.is_none();
        column = column.with_child(self.render_tile(0, "■", INBOX_GREY, inbox_active));

        // Pinned projects
        for (i, project) in PROJECTS.iter().enumerate() {
            let is_active = ACTIVE_INDEX == Some(i);
            let tile_index = 1 + i;
            column = column.with_child(self.render_tile(
                tile_index,
                project.glyph,
                project.color,
                is_active,
            ));
        }

        // + button
        let plus_index = self.tile_hover_states.len() - 1;
        column = column.with_child(self.render_plus(plus_index));

        let inner = Container::new(column.finish())
            .with_padding(
                Padding::uniform(0.)
                    .with_top(RAIL_VERTICAL_PADDING)
                    .with_bottom(RAIL_VERTICAL_PADDING),
            )
            .with_background_color(RAIL_BG)
            .finish();

        ConstrainedBox::new(inner).with_width(RAIL_WIDTH).finish()
    }

    fn render_tile(
        &self,
        hover_index: usize,
        glyph: &'static str,
        color: ColorU,
        is_active: bool,
    ) -> Box<dyn Element> {
        let mouse_state = self.tile_hover_states[hover_index].clone();
        let font_family = self.font_family;
        let glyph = glyph.to_string();

        let tile = Hoverable::new(mouse_state, move |hover| {
            let opacity = if is_active {
                RAIL_ACTIVE_TILE_OPACITY
            } else if hover.is_hovered() {
                RAIL_HOVER_TILE_OPACITY
            } else {
                RAIL_INACTIVE_TILE_OPACITY
            };
            let tile_bg = Fill::Solid(with_alpha_pct(color, opacity));

            let glyph_color = if is_active || hover.is_hovered() {
                TEXT_MAIN
            } else {
                with_alpha_pct(TEXT_MAIN, 70)
            };

            let glyph_el = Text::new_inline(glyph.clone(), font_family, RAIL_GLYPH_FONT_SIZE)
                .with_color(glyph_color)
                .finish();

            let inner = ConstrainedBox::new(Align::new(glyph_el).finish())
                .with_width(RAIL_ITEM_SIZE)
                .with_height(RAIL_ITEM_SIZE)
                .finish();

            Container::new(inner)
                .with_background(tile_bg)
                .with_corner_radius(CornerRadius::with_all(Radius::Pixels(RAIL_ITEM_RADIUS)))
                .finish()
        })
        .with_cursor(Cursor::PointingHand)
        .finish();

        // Wrap with the leading accent bar (active) or a transparent
        // spacer of the same width (inactive) so tiles never shift
        // horizontally when activation changes.
        let leading: Box<dyn Element> = if is_active {
            ConstrainedBox::new(
                Container::new(Empty::new().finish())
                    .with_background(Fill::Solid(ACCENT))
                    .with_corner_radius(CornerRadius::with_all(Radius::Pixels(
                        RAIL_ACCENT_BAR_WIDTH / 2.,
                    )))
                    .finish(),
            )
            .with_width(RAIL_ACCENT_BAR_WIDTH)
            .with_height(RAIL_ACCENT_BAR_HEIGHT)
            .finish()
        } else {
            ConstrainedBox::new(Empty::new().finish())
                .with_width(RAIL_ACCENT_BAR_WIDTH)
                .with_height(RAIL_ACCENT_BAR_HEIGHT)
                .finish()
        };

        Flex::row()
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_spacing(RAIL_ACCENT_BAR_GAP)
            .with_child(leading)
            .with_child(tile)
            .finish()
    }

    fn render_plus(&self, hover_index: usize) -> Box<dyn Element> {
        let mouse_state = self.tile_hover_states[hover_index].clone();
        let font_family = self.font_family;

        let tile = Hoverable::new(mouse_state, move |hover| {
            let hovered = hover.is_hovered();
            let glyph_color = if hovered {
                TEXT_MAIN
            } else {
                with_alpha_pct(TEXT_MAIN, 70)
            };
            let plus = Text::new_inline("+".to_string(), font_family, RAIL_GLYPH_FONT_SIZE + 1.)
                .with_color(glyph_color)
                .finish();
            let inner = ConstrainedBox::new(Align::new(plus).finish())
                .with_width(RAIL_ITEM_SIZE - 4.)
                .with_height(RAIL_ITEM_SIZE - 4.)
                .finish();
            let mut tile = Container::new(inner)
                .with_border(Border::all(1.).with_border_fill(Fill::Solid(if hovered {
                    FG_OVERLAY_4
                } else {
                    FG_OVERLAY_3
                })))
                .with_corner_radius(CornerRadius::with_all(Radius::Pixels(RAIL_ITEM_RADIUS)));
            if hovered {
                tile = tile.with_background(Fill::Solid(FG_OVERLAY_2));
            }
            tile.finish()
        })
        .with_cursor(Cursor::PointingHand)
        .finish();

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
    }

    fn render_legend(&self) -> Box<dyn Element> {
        let lines: &[(&str, ColorU)] = &[
            ("rail-playground", TEXT_MAIN),
            ("", TEXT_MAIN),
            ("Hover any tile to confirm hover styling.", with_alpha_pct(TEXT_MAIN, 80)),
            ("Active tile: top of the column (W).", with_alpha_pct(TEXT_MAIN, 80)),
            ("", TEXT_MAIN),
            ("Edit constants in root_view.rs:", with_alpha_pct(TEXT_MAIN, 80)),
            ("    RAIL_ITEM_SIZE       — tile dimension (px)", with_alpha_pct(TEXT_MAIN, 70)),
            ("    RAIL_HOVER_TILE_OPACITY  — hover fill alpha (0-100)", with_alpha_pct(TEXT_MAIN, 70)),
            ("    RAIL_ACTIVE_TILE_OPACITY — active fill alpha", with_alpha_pct(TEXT_MAIN, 70)),
            ("    RAIL_ITEM_RADIUS     — tile corner radius (px)", with_alpha_pct(TEXT_MAIN, 70)),
            ("    RAIL_ACCENT_BAR_*    — leading accent bar size", with_alpha_pct(TEXT_MAIN, 70)),
            ("", TEXT_MAIN),
            ("Save → cargo watch reruns this in seconds.", with_alpha_pct(TEXT_MAIN, 80)),
            ("Copy winning values to app/src/workspace/rail/view.rs.", with_alpha_pct(TEXT_MAIN, 80)),
        ];

        let mut col = Flex::column()
            .with_cross_axis_alignment(CrossAxisAlignment::Start)
            .with_spacing(4.);
        for (text, color) in lines {
            col = col.with_child(
                Text::new_inline((*text).to_string(), self.font_family, 13.)
                    .with_color(*color)
                    .finish(),
            );
        }

        Container::new(col.finish())
            .with_padding(Padding::uniform(24.))
            .finish()
    }
}

/// Set the alpha channel of a color to `pct` percent (0..=100), preserving
/// rgb. Mirrors the helper of the same name in the real rail.
fn with_alpha_pct(color: ColorU, pct: u8) -> ColorU {
    let pct = pct.min(100);
    let alpha = ((color.a as u32 * pct as u32) / 100) as u8;
    ColorU::new(color.r, color.g, color.b, alpha)
}
