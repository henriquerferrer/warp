//! "Pin a project" dialog (Task D5).
//!
//! Launched from the rail's `+` button to pin a new project, and from the
//! rail's right-click menu (Rename / Change color / Change glyph) to edit
//! an existing pinned project. The dialog is a `Modal<PinProjectDialog>`
//! whose body view renders four fields:
//!
//!   * folder picker — read-only path text alongside an "Open folder" button
//!     (the workspace shells out to the OS picker via
//!     `OpenPinProjectDirectoryPicker`),
//!   * single-line name editor,
//!   * 12-swatch color grid (3x4),
//!   * single-character glyph editor.
//!
//! On confirm the dialog emits `PinProjectDialogEvent::Submit { … }`; the
//! workspace dispatches `WorkspaceAction::PinProject` (when pinning new) or
//! the appropriate rename/recolor/set-glyph actions (when editing) with the
//! collected values.
//!
//! The dialog is intentionally minimal: 12 hard-coded swatches, no custom
//! color input, no emoji search. It mirrors the editor patterns already in
//! use elsewhere in workspace (see `tab_configs::new_worktree_modal`).

use std::path::PathBuf;

use pathfinder_color::ColorU;
use warp_core::ui::theme::color::internal_colors;
use warpui::elements::{
    Border, ChildView, ConstrainedBox, Container, CornerRadius, CrossAxisAlignment, Element,
    Empty, Fill as ElementFill, Flex, Hoverable, MainAxisAlignment, MainAxisSize,
    MouseStateHandle, Padding, ParentElement, Radius, Shrinkable, Stack, Text,
};
use warpui::fonts::{Properties, Weight};
use warpui::keymap::FixedBinding;
use warpui::platform::Cursor;
use warpui::ui_components::button::ButtonVariant;
use warpui::ui_components::components::{Coords, UiComponent, UiComponentStyles};
use warpui::{
    AppContext, Entity, SingletonEntity, TypedActionView, View, ViewContext, ViewHandle,
};

use crate::appearance::Appearance;
use crate::editor::{EditorView, Event as EditorEvent, SingleLineEditorOptions};
use crate::workspace::action::RailProjectEdit;

/// Registers ESC to close the dialog. Mirrors `NewWorktreeModal::init`.
pub fn init(app: &mut AppContext) {
    use warpui::keymap::macros::*;
    app.register_fixed_bindings(vec![FixedBinding::new(
        "escape",
        PinProjectDialogAction::Cancel,
        id!(PinProjectDialog::ui_name()),
    )]);
}

/// The 12 preset swatch colors offered in the dialog. Hex strings are stored
/// verbatim into `Project.color` (the rail renderer parses them via
/// `coloru_from_hex_string`).
pub const SWATCH_PALETTE: &[&str; 12] = &[
    "#E5484D", // red
    "#F76B15", // orange
    "#FFB224", // yellow
    "#46A758", // green
    "#12A594", // teal
    "#05A2C2", // cyan
    "#3E63DD", // blue
    "#5B5BD6", // indigo
    "#8E4EC6", // purple
    "#D6409F", // pink
    "#AD7F58", // brown
    "#8B8D98", // grey
];

/// Default color used when opening the dialog in "pin new" mode.
const DEFAULT_COLOR: &str = SWATCH_PALETTE[6]; // blue
/// Fallback glyph when the path/name has no usable first character.
const DEFAULT_GLYPH: &str = "?";

/// Dialog dimensions.
const DIALOG_WIDTH: f32 = 460.;
const HEADER_TITLE_FONT_SIZE: f32 = 16.;
const HEADER_PADDING_TOP: f32 = 24.;
const HEADER_PADDING_BOTTOM: f32 = 12.;
const CONTENT_HORIZONTAL_PADDING: f32 = 24.;
const SECTION_GAP: f32 = 18.;
const LABEL_BOTTOM_MARGIN: f32 = 6.;
const BODY_BOTTOM_PADDING: f32 = 20.;
const FOOTER_VERTICAL_PADDING: f32 = 12.;
const FOOTER_BUTTON_HEIGHT: f32 = 32.;
const FOOTER_BUTTON_HORIZONTAL_PADDING: f32 = 14.;
const FOOTER_BUTTON_GAP: f32 = 8.;
const FOOTER_BUTTON_RADIUS: Radius = Radius::Pixels(6.);
const SWATCH_SIZE: f32 = 28.;
const SWATCH_GAP: f32 = 8.;
const SWATCH_RADIUS: Radius = Radius::Pixels(6.);
const SWATCH_BORDER_WIDTH: f32 = 2.;
/// Height for the inline "Choose folder…" button. Editor-bearing form
/// fields don't get a fixed height — `EditorView::single_line` sizes
/// itself to its own line height + caret padding and ignores upstream
/// height constraints — so we only enforce a fixed height where it
/// actually matters (the inline button).
const FIELD_HEIGHT: f32 = 32.;
/// Vertical padding inside form fields (path display, name editor,
/// glyph editor). Symmetric so the field height = editor line height
/// + 2 × this. Matches the visual line-height of the inline button at
/// FIELD_HEIGHT.
const FIELD_VERTICAL_PADDING: f32 = 6.;
/// Minimum width for the inline "Choose folder…" button so it doesn't get
/// squeezed when the path text is long.
const FOLDER_BUTTON_MIN_WIDTH: f32 = 124.;
/// Width of the glyph editor field. Wide enough to display the live glyph
/// preview alongside the editor caret without truncation; narrow enough to
/// reinforce that the field accepts a single character.
const GLYPH_FIELD_WIDTH: f32 = 96.;

/// Mode in which the dialog was opened. Determines whether the path field is
/// editable (pin new) or locked (edit existing) and which event the dialog
/// emits on submit.
#[derive(Clone, Debug, PartialEq, Eq)]
enum DialogMode {
    PinNew,
    Edit { original_path: String },
}

/// Body view for the "Pin a project" modal.
///
/// Internal state stores the picked path, the active color/glyph, and edit
/// mouse states. The name editor is a `ViewHandle<EditorView>` whose buffer
/// text is the source of truth; the glyph editor likewise.
pub struct PinProjectDialog {
    name_editor: ViewHandle<EditorView>,
    glyph_editor: ViewHandle<EditorView>,
    path: Option<String>,
    color: String,
    mode: DialogMode,
    /// True once the user has typed in the name editor — auto-derive from
    /// path basename stops once the user takes over the field.
    name_user_modified: bool,
    /// True once the user has typed in the glyph editor — auto-derive from
    /// the name's first character stops once the user takes over the field.
    glyph_user_modified: bool,
    cancel_button_mouse_state: MouseStateHandle,
    confirm_button_mouse_state: MouseStateHandle,
    open_folder_button_mouse_state: MouseStateHandle,
    swatch_mouse_states: [MouseStateHandle; SWATCH_PALETTE.len()],
}

/// Events emitted by the dialog body to the workspace.
pub enum PinProjectDialogEvent {
    /// User pressed the "Open folder" button — workspace should open the
    /// OS folder picker and call [`PinProjectDialog::on_directory_picked`].
    PickDirectory,
    /// User confirmed. Carries the original path when editing so the
    /// workspace knows whether to dispatch `PinProject` (new) or
    /// rename/recolor/set-glyph (existing).
    Submit {
        original_path: Option<String>,
        path: String,
        name: String,
        color: String,
        glyph: String,
    },
    /// User cancelled (Cancel button or Esc).
    Close,
}

#[derive(Clone, Debug)]
pub enum PinProjectDialogAction {
    Cancel,
    Confirm,
    OpenFolder,
    SelectSwatch(usize),
}

impl PinProjectDialog {
    pub fn new(ctx: &mut ViewContext<Self>) -> Self {
        let name_editor = Self::build_name_editor(ctx);
        let glyph_editor = Self::build_glyph_editor(ctx);

        Self {
            name_editor,
            glyph_editor,
            path: None,
            color: DEFAULT_COLOR.to_string(),
            mode: DialogMode::PinNew,
            name_user_modified: false,
            glyph_user_modified: false,
            cancel_button_mouse_state: Default::default(),
            confirm_button_mouse_state: Default::default(),
            open_folder_button_mouse_state: Default::default(),
            swatch_mouse_states: Default::default(),
        }
    }

    fn build_name_editor(ctx: &mut ViewContext<Self>) -> ViewHandle<EditorView> {
        let editor = ctx.add_typed_action_view(|ctx| {
            let options = SingleLineEditorOptions::default();
            let mut editor = EditorView::single_line(options, ctx);
            editor.set_placeholder_text("Project name", ctx);
            editor
        });
        ctx.subscribe_to_view(&editor, |me, _, event, ctx| match event {
            EditorEvent::Edited(_) => {
                me.name_user_modified = true;
                me.maybe_autoderive_glyph(ctx);
                ctx.notify();
            }
            EditorEvent::Enter => me.try_submit(ctx),
            EditorEvent::Escape => ctx.emit(PinProjectDialogEvent::Close),
            _ => {}
        });
        editor
    }

    fn build_glyph_editor(ctx: &mut ViewContext<Self>) -> ViewHandle<EditorView> {
        let editor = ctx.add_typed_action_view(|ctx| {
            let options = SingleLineEditorOptions::default();
            let mut editor = EditorView::single_line(options, ctx);
            editor.set_placeholder_text("?", ctx);
            editor
        });
        ctx.subscribe_to_view(&editor, |me, _, event, ctx| match event {
            EditorEvent::Edited(_) => {
                me.glyph_user_modified = true;
                ctx.notify();
            }
            EditorEvent::Enter => me.try_submit(ctx),
            EditorEvent::Escape => ctx.emit(PinProjectDialogEvent::Close),
            _ => {}
        });
        editor
    }

    /// Called by the workspace before opening the dialog. Resets state to
    /// "pin new" mode (empty fields, default color/glyph).
    pub fn open_for_pin_new(&mut self, ctx: &mut ViewContext<Self>) {
        self.mode = DialogMode::PinNew;
        self.path = None;
        self.color = DEFAULT_COLOR.to_string();
        self.name_user_modified = false;
        self.glyph_user_modified = false;
        self.name_editor.update(ctx, |e, ctx| {
            e.clear_buffer_and_reset_undo_stack(ctx);
        });
        self.glyph_editor.update(ctx, |e, ctx| {
            e.clear_buffer_and_reset_undo_stack(ctx);
        });
        ctx.focus(&self.name_editor);
        ctx.notify();
    }

    /// Called by the workspace before opening the dialog in edit mode. The
    /// path is locked (the rail does not support changing a pinned project's
    /// path); name/color/glyph are pre-populated.
    pub fn open_for_edit(&mut self, edit: RailProjectEdit, ctx: &mut ViewContext<Self>) {
        self.mode = DialogMode::Edit {
            original_path: edit.path.clone(),
        };
        self.path = Some(edit.path);
        self.color = edit.color;
        // Treat both fields as "user modified" so the auto-derive heuristics
        // don't overwrite the persisted values when the user picks a new
        // folder later (in pin-new flow that path is unreachable).
        self.name_user_modified = true;
        self.glyph_user_modified = true;
        self.name_editor.update(ctx, |e, ctx| {
            e.clear_buffer_and_reset_undo_stack(ctx);
            e.set_buffer_text(&edit.name, ctx);
        });
        self.glyph_editor.update(ctx, |e, ctx| {
            e.clear_buffer_and_reset_undo_stack(ctx);
            e.set_buffer_text(&edit.glyph, ctx);
        });
        ctx.focus(&self.name_editor);
        ctx.notify();
    }

    /// Called by the workspace after the OS folder picker resolves.
    pub fn on_directory_picked(&mut self, path: PathBuf, ctx: &mut ViewContext<Self>) {
        let path_str = path.to_string_lossy().to_string();
        self.path = Some(path_str.clone());

        // Auto-derive the name from the basename until the user takes over
        // the field.
        if !self.name_user_modified {
            let basename = path
                .file_name()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| path_str.clone());
            self.name_editor.update(ctx, |e, ctx| {
                e.clear_buffer_and_reset_undo_stack(ctx);
                e.set_buffer_text(&basename, ctx);
            });
        }
        // Re-derive the glyph from the (possibly new) name.
        self.maybe_autoderive_glyph(ctx);
        ctx.notify();
    }

    /// If the user hasn't manually edited the glyph field, set it to the
    /// uppercased first character of the current name.
    fn maybe_autoderive_glyph(&mut self, ctx: &mut ViewContext<Self>) {
        if self.glyph_user_modified {
            return;
        }
        let name = self.name_editor.as_ref(ctx).buffer_text(ctx);
        let new_glyph = name
            .trim()
            .chars()
            .next()
            .map(|c| c.to_uppercase().to_string())
            .unwrap_or_else(|| DEFAULT_GLYPH.to_string());
        self.glyph_editor.update(ctx, |e, ctx| {
            e.clear_buffer_and_reset_undo_stack(ctx);
            e.set_buffer_text(&new_glyph, ctx);
        });
    }

    fn try_submit(&mut self, ctx: &mut ViewContext<Self>) {
        let Some(path) = self.path.clone() else {
            return;
        };
        let name = self.name_editor.as_ref(ctx).buffer_text(ctx).trim().to_string();
        if name.is_empty() {
            return;
        }
        let glyph_text = self.glyph_editor.as_ref(ctx).buffer_text(ctx);
        let glyph = first_glyph(&glyph_text)
            .or_else(|| name.chars().next().map(|c| c.to_uppercase().to_string()))
            .unwrap_or_else(|| DEFAULT_GLYPH.to_string());

        let original_path = match &self.mode {
            DialogMode::PinNew => None,
            DialogMode::Edit { original_path } => Some(original_path.clone()),
        };

        ctx.emit(PinProjectDialogEvent::Submit {
            original_path,
            path,
            name,
            color: self.color.clone(),
            glyph,
        });
    }

    fn render_section_label(text: &str, appearance: &Appearance) -> Box<dyn Element> {
        let theme = appearance.theme();
        Container::new(
            Text::new_inline(
                text.to_string(),
                appearance.ui_font_family(),
                appearance.ui_font_size(),
            )
            .with_color(theme.sub_text_color(theme.background()).into())
            .finish(),
        )
        .with_margin_bottom(LABEL_BOTTOM_MARGIN)
        .finish()
    }

    fn render_path_row(&self, appearance: &Appearance) -> Box<dyn Element> {
        let theme = appearance.theme();
        let main_text = theme.main_text_color(theme.background());
        let sub_text = theme.sub_text_color(theme.background());

        let path_text_str = self
            .path
            .clone()
            .unwrap_or_else(|| "No folder selected".to_string());
        let path_color = if self.path.is_some() { main_text } else { sub_text };
        let path_label = Text::new_inline(
            path_text_str,
            appearance.ui_font_family(),
            appearance.ui_font_size(),
        )
        .with_color(path_color.into())
        .finish();
        // Read-only text styled with the same chrome as the editor fields
        // (matching FIELD_VERTICAL_PADDING + corner radius + border + bg)
        // so all three form fields end up at the same visual height.
        let path_text = Container::new(path_label)
            .with_padding_left(10.)
            .with_padding_right(10.)
            .with_padding_top(FIELD_VERTICAL_PADDING)
            .with_padding_bottom(FIELD_VERTICAL_PADDING)
            .with_background(internal_colors::fg_overlay_1(theme))
            .with_corner_radius(CornerRadius::with_all(Radius::Pixels(6.)))
            .with_border(Border::all(1.).with_border_fill(internal_colors::fg_overlay_3(theme)))
            .finish();

        // The path field is read-only when editing an existing pinned
        // project — the rail does not support changing a project's path.
        let editable = matches!(self.mode, DialogMode::PinNew);

        let mut row = Flex::row()
            .with_main_axis_size(MainAxisSize::Max)
            .with_cross_axis_alignment(CrossAxisAlignment::Center)
            .with_spacing(8.)
            .with_child(Shrinkable::new(1., path_text).finish());

        if editable {
            // The button uses the `Basic` variant — a subtle filled chip that
            // pairs cleanly with the read-only path field beside it. `Outlined`
            // would create a competing border next to the field's own border.
            // A min-width keeps the label "Choose folder…" from being squeezed
            // when the path text is short.
            let label = if self.path.is_some() {
                "Change folder…".to_string()
            } else {
                "Choose folder…".to_string()
            };
            let button = appearance
                .ui_builder()
                .button(
                    ButtonVariant::Basic,
                    self.open_folder_button_mouse_state.clone(),
                )
                .with_text_label(label)
                .with_style(UiComponentStyles {
                    height: Some(FIELD_HEIGHT),
                    width: Some(FOLDER_BUTTON_MIN_WIDTH),
                    padding: Some(
                        Coords::uniform(0.)
                            .left(FOOTER_BUTTON_HORIZONTAL_PADDING)
                            .right(FOOTER_BUTTON_HORIZONTAL_PADDING),
                    ),
                    border_radius: Some(CornerRadius::with_all(FOOTER_BUTTON_RADIUS)),
                    ..Default::default()
                })
                .build()
                .on_click(|ctx, _, _| {
                    ctx.dispatch_typed_action(PinProjectDialogAction::OpenFolder);
                })
                .finish();
            row = row.with_child(button);
        }

        row.finish()
    }

    fn render_color_grid(&self, appearance: &Appearance) -> Box<dyn Element> {
        let mut rows = Flex::column()
            .with_main_axis_size(MainAxisSize::Min)
            .with_cross_axis_alignment(CrossAxisAlignment::Start)
            .with_spacing(SWATCH_GAP);

        // 3 rows of 4 swatches.
        let columns = 4usize;
        for row_idx in 0..(SWATCH_PALETTE.len() / columns) {
            let mut row = Flex::row()
                .with_main_axis_size(MainAxisSize::Min)
                .with_cross_axis_alignment(CrossAxisAlignment::Center)
                .with_spacing(SWATCH_GAP);
            for col_idx in 0..columns {
                let i = row_idx * columns + col_idx;
                row = row.with_child(self.render_swatch(i, appearance));
            }
            rows = rows.with_child(row.finish());
        }

        rows.finish()
    }

    fn render_swatch(&self, index: usize, appearance: &Appearance) -> Box<dyn Element> {
        let hex = SWATCH_PALETTE[index];
        let is_selected =
            self.color.eq_ignore_ascii_case(hex) || self.color.eq_ignore_ascii_case(&hex[1..]);
        let mouse_state = self.swatch_mouse_states[index].clone();
        let color = parse_hex_color(hex);
        // Selected swatches get an outline using the theme accent color so
        // selection reads consistently with other rail/active-state cues.
        // (Earlier this was hardcoded to white, which clashed in light themes.)
        let accent_fill = ElementFill::Solid(appearance.theme().accent().into());

        Hoverable::new(mouse_state, move |hover| {
            let inner = ConstrainedBox::new(Empty::new().finish())
                .with_width(SWATCH_SIZE)
                .with_height(SWATCH_SIZE)
                .finish();
            let mut tile = Container::new(inner)
                .with_background(ElementFill::Solid(color))
                .with_corner_radius(CornerRadius::with_all(SWATCH_RADIUS));
            if is_selected {
                tile = tile.with_border(
                    Border::all(SWATCH_BORDER_WIDTH).with_border_fill(accent_fill),
                );
            } else if hover.is_hovered() {
                // Subtle hover ring at half the selected-border width so
                // hovered-but-unselected swatches feel responsive without
                // being mistaken for the active selection.
                tile = tile.with_border(
                    Border::all(SWATCH_BORDER_WIDTH / 2.)
                        .with_border_fill(accent_fill),
                );
            }
            tile.finish()
        })
        .on_click(move |ctx, _, _| {
            ctx.dispatch_typed_action(PinProjectDialogAction::SelectSwatch(index));
        })
        .with_cursor(Cursor::PointingHand)
        .finish()
    }

    fn can_submit(&self, app: &AppContext) -> bool {
        self.path.is_some()
            && !self
                .name_editor
                .as_ref(app)
                .buffer_text(app)
                .trim()
                .is_empty()
    }
}

impl Entity for PinProjectDialog {
    type Event = PinProjectDialogEvent;
}

impl View for PinProjectDialog {
    fn ui_name() -> &'static str {
        "PinProjectDialog"
    }

    fn render(&self, app: &AppContext) -> Box<dyn Element> {
        let appearance = Appearance::as_ref(app);
        let theme = appearance.theme();
        let main_text = theme.main_text_color(theme.background());
        let can_submit = self.can_submit(app);

        let title_str = match &self.mode {
            DialogMode::PinNew => "Pin a project",
            DialogMode::Edit { .. } => "Edit pinned project",
        };

        // ── Header ──────────────────────────────────────────────────────
        let header = {
            let title = Text::new_inline(
                title_str.to_string(),
                appearance.ui_font_family(),
                HEADER_TITLE_FONT_SIZE,
            )
            .with_color(theme.active_ui_text_color().into())
            .with_style(Properties::default().weight(Weight::Bold))
            .finish();

            Container::new(
                Flex::row()
                    .with_main_axis_size(MainAxisSize::Max)
                    .with_main_axis_alignment(MainAxisAlignment::Start)
                    .with_cross_axis_alignment(CrossAxisAlignment::Center)
                    .with_child(Shrinkable::new(1., title).finish())
                    .finish(),
            )
            .with_padding(
                Padding::uniform(0.)
                    .with_top(HEADER_PADDING_TOP)
                    .with_bottom(HEADER_PADDING_BOTTOM)
                    .with_left(CONTENT_HORIZONTAL_PADDING)
                    .with_right(CONTENT_HORIZONTAL_PADDING),
            )
            .finish()
        };

        // ── Body ────────────────────────────────────────────────────────
        let mut body = Flex::column()
            .with_main_axis_size(MainAxisSize::Min)
            .with_cross_axis_alignment(CrossAxisAlignment::Stretch);

        // Folder picker
        body.add_child(Self::render_section_label("Folder", appearance));
        body.add_child(self.render_path_row(appearance));

        // Name field
        body.add_child(
            Container::new(Self::render_section_label("Name", appearance))
                .with_margin_top(SECTION_GAP)
                .finish(),
        );
        // Editor renders at its own natural single-line height; we just
        // wrap it in a Container that supplies the form-field chrome
        // (background fill, 1px outline, rounded corners). Mirroring the
        // height with a ConstrainedBox here would clip the editor — its
        // intrinsic line height + caret padding is taller than 32px.
        let name_field = Container::new(ChildView::new(&self.name_editor).finish())
            .with_padding_left(10.)
            .with_padding_right(10.)
            .with_padding_top(FIELD_VERTICAL_PADDING)
            .with_padding_bottom(FIELD_VERTICAL_PADDING)
            .with_background(internal_colors::fg_overlay_1(theme))
            .with_corner_radius(CornerRadius::with_all(Radius::Pixels(6.)))
            .with_border(Border::all(1.).with_border_fill(internal_colors::fg_overlay_3(theme)))
            .finish();
        body.add_child(name_field);

        // Color grid
        body.add_child(
            Container::new(Self::render_section_label("Color", appearance))
                .with_margin_top(SECTION_GAP)
                .finish(),
        );
        body.add_child(self.render_color_grid(appearance));

        // Glyph field
        body.add_child(
            Container::new(Self::render_section_label("Glyph", appearance))
                .with_margin_top(SECTION_GAP)
                .finish(),
        );
        // Same chrome as `name_field`; only difference is the explicit
        // width constraint (the field accepts a single character, so a
        // narrow box reads correctly).
        let glyph_field = ConstrainedBox::new(
            Container::new(ChildView::new(&self.glyph_editor).finish())
                .with_padding_left(10.)
                .with_padding_right(10.)
                .with_padding_top(FIELD_VERTICAL_PADDING)
                .with_padding_bottom(FIELD_VERTICAL_PADDING)
                .with_background(internal_colors::fg_overlay_1(theme))
                .with_corner_radius(CornerRadius::with_all(Radius::Pixels(6.)))
                .with_border(Border::all(1.).with_border_fill(internal_colors::fg_overlay_3(theme)))
                .finish(),
        )
        .with_width(GLYPH_FIELD_WIDTH)
        .finish();
        body.add_child(glyph_field);

        let body_container = Container::new(body.finish())
            .with_padding(
                Padding::uniform(0.)
                    .with_left(CONTENT_HORIZONTAL_PADDING)
                    .with_right(CONTENT_HORIZONTAL_PADDING)
                    .with_bottom(BODY_BOTTOM_PADDING),
            )
            .finish();

        // ── Footer ──────────────────────────────────────────────────────
        let text_button_base = UiComponentStyles {
            font_size: Some(appearance.ui_font_size() + 2.),
            font_weight: Some(Weight::Semibold),
            height: Some(FOOTER_BUTTON_HEIGHT),
            padding: Some(
                Coords::uniform(0.)
                    .left(FOOTER_BUTTON_HORIZONTAL_PADDING)
                    .right(FOOTER_BUTTON_HORIZONTAL_PADDING),
            ),
            background: Some(ElementFill::None),
            border_width: Some(0.),
            border_radius: Some(CornerRadius::with_all(FOOTER_BUTTON_RADIUS)),
            ..Default::default()
        };

        let cancel_button = appearance
            .ui_builder()
            .button(ButtonVariant::Text, self.cancel_button_mouse_state.clone())
            .with_text_label("Cancel".to_string())
            .with_style(text_button_base)
            .with_style(UiComponentStyles {
                font_color: Some(main_text.into()),
                ..Default::default()
            })
            .build()
            .on_click(|ctx, _, _| {
                ctx.dispatch_typed_action(PinProjectDialogAction::Cancel);
            })
            .finish();

        let confirm_label = match &self.mode {
            DialogMode::PinNew => "Pin",
            DialogMode::Edit { .. } => "Save",
        }
        .to_string();
        let confirm_button = {
            let font_color = if can_submit {
                main_text
            } else {
                theme.disabled_text_color(theme.background())
            };
            let mut builder = appearance
                .ui_builder()
                .button(
                    ButtonVariant::Text,
                    self.confirm_button_mouse_state.clone(),
                )
                .with_text_label(confirm_label)
                .with_style(text_button_base)
                .with_style(UiComponentStyles {
                    font_color: Some(font_color.into()),
                    ..Default::default()
                });
            if !can_submit {
                builder = builder.with_cursor(None);
            }
            if can_submit {
                builder
                    .build()
                    .on_click(|ctx, _, _| {
                        ctx.dispatch_typed_action(PinProjectDialogAction::Confirm);
                    })
                    .finish()
            } else {
                builder.build().disable().finish()
            }
        };

        let button_row = Container::new(
            Flex::row()
                .with_main_axis_size(MainAxisSize::Max)
                .with_main_axis_alignment(MainAxisAlignment::End)
                .with_cross_axis_alignment(CrossAxisAlignment::Center)
                .with_spacing(FOOTER_BUTTON_GAP)
                .with_child(cancel_button)
                .with_child(confirm_button)
                .finish(),
        )
        .with_padding(
            Padding::uniform(FOOTER_VERTICAL_PADDING)
                .with_left(CONTENT_HORIZONTAL_PADDING)
                .with_right(CONTENT_HORIZONTAL_PADDING),
        )
        .finish();

        let footer = Container::new(button_row)
            .with_border(Border::top(1.).with_border_fill(theme.outline()))
            .finish();

        // Wrap in a Stack so the modal wrapper can size it correctly.
        let column = Flex::column()
            .with_main_axis_size(MainAxisSize::Min)
            .with_cross_axis_alignment(CrossAxisAlignment::Stretch)
            .with_child(header)
            .with_child(body_container)
            .with_child(footer)
            .finish();

        Stack::new().with_child(column).finish()
    }
}

impl TypedActionView for PinProjectDialog {
    type Action = PinProjectDialogAction;

    fn handle_action(&mut self, action: &Self::Action, ctx: &mut ViewContext<Self>) {
        match action {
            PinProjectDialogAction::Cancel => {
                ctx.emit(PinProjectDialogEvent::Close);
            }
            PinProjectDialogAction::Confirm => self.try_submit(ctx),
            PinProjectDialogAction::OpenFolder => {
                ctx.emit(PinProjectDialogEvent::PickDirectory);
            }
            PinProjectDialogAction::SelectSwatch(index) => {
                if let Some(hex) = SWATCH_PALETTE.get(*index) {
                    self.color = (*hex).to_string();
                    ctx.notify();
                }
            }
        }
    }
}

/// Modal dimensions exported so the workspace can size the wrapper.
pub const PIN_DIALOG_WIDTH: f32 = DIALOG_WIDTH;
/// Approximate dialog height — the body grows slightly when in pin-new mode
/// (Open folder button is shown), but a fixed height keeps the modal stable.
pub const PIN_DIALOG_HEIGHT: f32 = 460.;

/// Parse a `#rrggbb` hex string into a `ColorU`. Returns opaque grey on
/// parse failure rather than panicking.
fn parse_hex_color(s: &str) -> ColorU {
    warp_core::ui::color::hex_color::coloru_from_hex_string(s)
        .unwrap_or(ColorU::new(154, 160, 166, 255))
}

/// Return the first `char` of `s` as a single-char string, or `None` if `s`
/// is empty / whitespace.
fn first_glyph(s: &str) -> Option<String> {
    let trimmed = s.trim();
    trimmed.chars().next().map(|c| c.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_glyph_picks_first_char() {
        assert_eq!(first_glyph("Hi"), Some("H".to_string()));
        assert_eq!(first_glyph(""), None);
        assert_eq!(first_glyph("   "), None);
        // Multi-byte: takes the full codepoint, not a byte slice.
        assert_eq!(first_glyph("🚀!"), Some("🚀".to_string()));
    }

    #[test]
    fn swatch_palette_has_twelve_entries() {
        assert_eq!(SWATCH_PALETTE.len(), 12);
        // All entries should be parseable as hex colors.
        for hex in SWATCH_PALETTE.iter() {
            assert!(
                warp_core::ui::color::hex_color::coloru_from_hex_string(hex).is_ok(),
                "swatch {hex} did not parse"
            );
        }
    }
}
