//! Product colours, typography and SDK theme. Font bytes and platform preferences are supplied by the host.
use egui::{Color32, CornerRadius, FontFamily, FontId, Stroke, Visuals};
use std::sync::Arc;
pub const FONT_SEMIBOLD: &str = "semibold";

/// Shared colour-label palette for badges, swatches and feedback.
pub fn label_color(label: lightcraft_workspace_api::filterbar::ColorLabel) -> Color32 {
    use lightcraft_workspace_api::filterbar::ColorLabel;
    match label {
        ColorLabel::Red => Color32::from_rgb(222, 72, 72),
        ColorLabel::Yellow => Color32::from_rgb(232, 196, 58),
        ColorLabel::Green => Color32::from_rgb(88, 176, 92),
        ColorLabel::Blue => Color32::from_rgb(72, 130, 222),
        ColorLabel::Purple => Color32::from_rgb(158, 100, 210),
    }
}
#[derive(Clone, Copy, Debug)]
pub struct Tokens {
    /// Top bar, side panels, bottom bar, tool strip.
    pub chrome: Color32,
    /// Photo canvas (detail view) and filmstrip.
    pub canvas: Color32,
    /// Grid background behind the cells.
    pub grid_bg: Color32,
    pub cell: Color32,
    pub cell_selected: Color32,
    /// A thumbnail's place while its picture is still being made: static, apart from the grid, the
    /// cells and the canvas in every theme.
    pub skeleton: Color32,
    /// The ring round the active photo (outer line, 3 pt): 3:1 or more against the grid and the
    /// square grid's cells. The photo itself is parted from it by [`Tokens::ring_inner`].
    pub ring_active: Color32,
    /// The thin line (1 pt) between the active photo and its ring: the ring's opposite, so the ring
    /// reads on a photo of any brightness.
    pub ring_inner: Color32,
    /// The ring round the other selected photos (1.5 pt, against the active one's 3 pt): 3:1 or
    /// more against the grid.
    pub ring_selected: Color32,
    pub divider: Color32,
    pub inset: Color32,
    /// The scopes' plot surface: dark in every theme, so the traces keep the contrast they were chosen for.
    pub scope_plot: Color32,
    /// A scope's graticule lines on [`Tokens::scope_plot`]: 3:1 or more against it.
    pub scope_grid: Color32,
    /// The red channel's trace on [`Tokens::scope_plot`]: 3:1 or more against it.
    pub scope_red: Color32,
    /// The green channel's trace: 3:1 or more against [`Tokens::scope_plot`]; the three summed come out near neutral.
    pub scope_green: Color32,
    /// The blue channel's trace: 3:1 or more against [`Tokens::scope_plot`].
    pub scope_blue: Color32,
    pub field: Color32,
    pub field_border: Color32,
    pub button: Color32,
    pub button_border: Color32,
    pub hover: Color32,
    pub pressed: Color32,
    pub tool_active: Color32,
    pub text: Color32,
    pub text_label: Color32,
    pub text_dim: Color32,
    pub text_disabled: Color32,
    /// Icon glyphs in the chrome.
    pub icon: Color32,
    pub track: Color32,
    pub thumb: Color32,
    pub thumb_hover: Color32,
    pub accent: Color32,
    /// The keyboard focus ring: 3:1 or more against the controls, their hover and pressed fills.
    /// The accent in the light themes; a lighter blue in the dark ones, where the accent is too dark.
    pub focus: Color32,
    pub star: Color32,
    pub pick: Color32,
    pub reject: Color32,
    /// Cautionary notices (e.g. a raw shown from its embedded preview): a muted amber.
    pub caution: Color32,
    pub mask_overlay: Color32,
    // The Map view's marks. They are drawn on map tiles, which are pictures no theme changes, so every
    // theme starts from the same colours, picked to stand out on light streets, green parks and blue
    // water; a theme that needs others sets them here.
    /// A photo's pin, and the pins' legend dot.
    pub map_pin: Color32,
    /// A selected photo's pin, and a cluster badge with a selected photo in it.
    pub map_pin_selected: Color32,
    /// A cluster's badge.
    pub map_badge: Color32,
    /// The outline of a mark, and of a hovered one.
    pub map_edge: Color32,
    pub map_edge_hover: Color32,
    /// Text and dots on a mark, and dark text on the light selected badge.
    pub map_mark_text: Color32,
    pub map_mark_text_on_light: Color32,
    /// The selected-count bubble on a badge.
    pub map_selected_bubble: Color32,
    /// The tile credit: dark text on a light plate, as on the tiles it sits on.
    pub map_credit_text: Color32,
    pub map_credit_plate: Color32,
    /// A saved location's circle, a private one's, and the name written over the map.
    pub map_location: Color32,
    pub map_location_private: Color32,
    pub map_location_label: Color32,
    /// A track log, and the casing that lifts it off the tiles.
    pub map_track: Color32,
    pub map_track_casing: Color32,
    // metrics (points)
    pub top_bar_h: f32,
    pub bottom_bar_h: f32,
    pub panel_w: f32,
    pub strip_w: f32,
    pub slider_row_h: f32,
    pub section_h: f32,
    pub film_h: f32,
}

/// An interface theme. Each belongs to the dark or the light family.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ThemeKind {
    #[default]
    Charcoal,
    Midnight,
    Silver,
    Paper,
}

impl ThemeKind {
    pub const ALL: [ThemeKind; 4] = [ThemeKind::Charcoal, ThemeKind::Midnight, ThemeKind::Silver, ThemeKind::Paper];

    pub fn is_dark(self) -> bool {
        matches!(self, ThemeKind::Charcoal | ThemeKind::Midnight)
    }

    /// The theme's id (settings value and command suffix).
    pub fn id(self) -> &'static str {
        match self {
            ThemeKind::Charcoal => "charcoal",
            ThemeKind::Midnight => "midnight",
            ThemeKind::Silver => "silver",
            ThemeKind::Paper => "paper",
        }
    }

    /// The English display name.
    pub fn label(self) -> &'static str {
        match self {
            ThemeKind::Charcoal => "Charcoal",
            ThemeKind::Midnight => "Midnight",
            ThemeKind::Silver => "Silver",
            ThemeKind::Paper => "Paper",
        }
    }
}

impl Default for Tokens {
    fn default() -> Self {
        Tokens {
            chrome: Color32::from_rgb(0x1d, 0x1d, 0x1d),
            canvas: Color32::from_rgb(0x12, 0x12, 0x12),
            grid_bg: Color32::from_rgb(0x0f, 0x0f, 0x0f),
            cell: Color32::from_rgb(0x1c, 0x1c, 0x1c),
            cell_selected: Color32::from_rgb(0x2d, 0x2d, 0x2d),
            skeleton: Color32::from_rgb(0x25, 0x25, 0x25),
            ring_active: Color32::from_rgb(0xff, 0xff, 0xff),
            ring_inner: Color32::from_rgb(0x00, 0x00, 0x00),
            ring_selected: Color32::from_rgb(0xc0, 0xc0, 0xc0),
            divider: Color32::from_rgb(0x2c, 0x2c, 0x2c),
            inset: Color32::from_rgb(0x26, 0x26, 0x26),
            scope_plot: Color32::from_rgb(0x10, 0x12, 0x17),
            scope_grid: Color32::from_rgb(0x7a, 0x7e, 0x88),
            scope_red: Color32::from_rgb(255, 70, 56),
            scope_green: Color32::from_rgb(52, 224, 84),
            scope_blue: Color32::from_rgb(60, 96, 255),
            field: Color32::from_rgb(0x16, 0x16, 0x16),
            field_border: Color32::from_rgb(0x3c, 0x3c, 0x3c),
            button: Color32::from_rgb(0x2f, 0x2f, 0x2f),
            button_border: Color32::from_rgb(0x4c, 0x4c, 0x4c),
            hover: Color32::from_rgb(0x3a, 0x3a, 0x3a),
            pressed: Color32::from_rgb(0x48, 0x48, 0x48),
            tool_active: Color32::from_rgb(0x13, 0x36, 0x60),
            text: Color32::from_rgb(0xe2, 0xe2, 0xe2),
            text_label: Color32::from_rgb(0xbc, 0xbc, 0xbc),
            text_dim: Color32::from_rgb(0xa6, 0xa6, 0xa6),
            text_disabled: Color32::from_rgb(0x5c, 0x5c, 0x5c),
            icon: Color32::from_rgb(0x9a, 0x9a, 0x9a),
            track: Color32::from_rgb(0x5a, 0x5a, 0x5a),
            thumb: Color32::from_rgb(0xa0, 0xa0, 0xa0),
            thumb_hover: Color32::from_rgb(0xe0, 0xe0, 0xe0),
            accent: Color32::from_rgb(0x01, 0x65, 0xdd),
            focus: Color32::from_rgb(0x5a, 0x9b, 0xff),
            star: Color32::from_rgb(0xd8, 0xd8, 0xd8),
            pick: Color32::from_rgb(0xf0, 0xf0, 0xf0),
            reject: Color32::from_rgb(0xe0, 0x4a, 0x4a),
            caution: Color32::from_rgb(0xe3, 0xa8, 0x3c),
            mask_overlay: Color32::from_rgba_unmultiplied(0xe0, 0x20, 0x30, 110),
            map_pin: Color32::from_rgb(255, 115, 0),
            map_pin_selected: Color32::from_rgb(255, 204, 0),
            map_badge: Color32::from_rgb(240, 100, 20),
            map_edge: Color32::from_black_alpha(170),
            map_edge_hover: Color32::WHITE,
            map_mark_text: Color32::WHITE,
            map_mark_text_on_light: Color32::BLACK,
            map_selected_bubble: Color32::from_rgb(30, 110, 230),
            map_credit_text: Color32::from_gray(38),
            map_credit_plate: Color32::from_rgba_premultiplied(205, 205, 205, 205),
            map_location: Color32::from_rgb(255, 204, 0),
            map_location_private: Color32::from_rgb(230, 80, 80),
            map_location_label: Color32::from_gray(20),
            map_track: Color32::from_rgb(0xff, 0x3d, 0x8b),
            map_track_casing: Color32::from_rgba_premultiplied(0x10, 0x10, 0x18, 0xb0),
            top_bar_h: 42.0,
            bottom_bar_h: 48.0,
            panel_w: 270.0,
            strip_w: 48.0,
            slider_row_h: 45.0,
            section_h: 57.0,
            film_h: 142.0,
        }
    }
}

impl Tokens {
    /// The tokens of `kind`. Metrics are shared; only colours change.
    pub fn for_kind(kind: ThemeKind) -> Tokens {
        let rgb = |v: u32| Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8);
        let base = Tokens::default();
        match kind {
            ThemeKind::Charcoal => base,
            ThemeKind::Midnight => Tokens {
                chrome: rgb(0x161616),
                canvas: rgb(0x0a0a0a),
                grid_bg: rgb(0x080808),
                cell: rgb(0x121212),
                cell_selected: rgb(0x262626),
                skeleton: rgb(0x1d1d1d),
                divider: rgb(0x262626),
                inset: rgb(0x202020),
                field: rgb(0x0e0e0e),
                field_border: rgb(0x333333),
                button: rgb(0x262626),
                button_border: rgb(0x404040),
                hover: rgb(0x313131),
                pressed: rgb(0x404040),
                tool_active: rgb(0x0f325c),
                text_dim: rgb(0x9e9e9e),
                ..base
            },
            ThemeKind::Silver => Tokens {
                ring_active: rgb(0x141414),
                ring_inner: rgb(0xffffff),
                ring_selected: rgb(0x4a4a4a),
                chrome: rgb(0xe6e6e6),
                canvas: rgb(0xcfcfcf),
                grid_bg: rgb(0xd9d9d9),
                cell: rgb(0xcbcbcb),
                cell_selected: rgb(0xb8b8b8),
                skeleton: rgb(0xa6a6a6),
                divider: rgb(0xc4c4c4),
                inset: rgb(0xdcdcdc),
                field: rgb(0xf0f0f0),
                field_border: rgb(0xb8b8b8),
                button: rgb(0xffffff),
                button_border: rgb(0xb0b0b0),
                hover: rgb(0xd6d6d6),
                pressed: rgb(0xbebebe),
                tool_active: rgb(0xb6c9e1),
                text: rgb(0x1c1c1c),
                text_label: rgb(0x383838),
                text_dim: rgb(0x484848),
                text_disabled: rgb(0xa2a2a2),
                icon: rgb(0x555555),
                track: rgb(0xa8a8a8),
                thumb: rgb(0x5e5e5e),
                thumb_hover: rgb(0x262626),
                accent: rgb(0x0a62d0),
                focus: rgb(0x0a62d0),
                star: rgb(0x3a3a3a),
                pick: rgb(0x2a2a2a),
                reject: rgb(0xc83434),
                caution: rgb(0xb0761a),
                ..base
            },
            ThemeKind::Paper => Tokens {
                ring_active: rgb(0x141414),
                ring_inner: rgb(0xffffff),
                ring_selected: rgb(0x4a4a4a),
                chrome: rgb(0xfafafa),
                canvas: rgb(0xececec),
                grid_bg: rgb(0xf2f2f2),
                cell: rgb(0xe8e8e8),
                cell_selected: rgb(0xd2d2d2),
                skeleton: rgb(0xbcbcbc),
                divider: rgb(0xe0e0e0),
                inset: rgb(0xf0f0f0),
                field: rgb(0xffffff),
                field_border: rgb(0xcccccc),
                button: rgb(0xebebeb),
                button_border: rgb(0xc6c6c6),
                hover: rgb(0xdcdcdc),
                pressed: rgb(0xc6c6c6),
                tool_active: rgb(0xc5d9f1),
                text: rgb(0x161616),
                text_label: rgb(0x343434),
                text_dim: rgb(0x5a5a5a),
                text_disabled: rgb(0xababab),
                icon: rgb(0x585858),
                track: rgb(0xbdbdbd),
                thumb: rgb(0x606060),
                thumb_hover: rgb(0x202020),
                accent: rgb(0x0a62d0),
                focus: rgb(0x0a62d0),
                star: rgb(0x3a3a3a),
                pick: rgb(0x2a2a2a),
                reject: rgb(0xc83434),
                caution: rgb(0xb0761a),
                ..base
            },
        }
    }

    pub fn get(ctx: &egui::Context) -> Tokens {
        ctx.data(|d| d.get_temp::<Tokens>(egui::Id::NULL)).unwrap_or_default()
    }
    pub fn font(&self, size: f32) -> FontId {
        FontId::proportional(size)
    }
    pub fn semibold(&self, size: f32) -> FontId {
        FontId::new(size, FontFamily::Name(FONT_SEMIBOLD.into()))
    }
}

/// Points one mouse-wheel notch (a line) scrolls.
pub const WHEEL_LINE_POINTS: f32 = 100.0;

/// Share of its visible size one mouse-wheel notch scrolls the photo grid and the filmstrip (Lightroom
/// Classic: three notches move a photo from one edge to the other, at any window size).
pub const WHEEL_STRIP_SHARE: f32 = 1.0 / 3.0;

/// Zoom per wheel point (`exp(speed × points)`): egui's 1/200 at its stock 40-point notch, rescaled so
/// one notch still zooms the same amount now that it scrolls [`WHEEL_LINE_POINTS`].
pub const WHEEL_ZOOM_PER_POINT: f32 = 40.0 / 200.0 / WHEEL_LINE_POINTS;

fn theme_id() -> egui::Id {
    egui::Id::unique("lightcraft-theme")
}

/// The framework theme for `kind`: the suite default with LightCraft's own colours pinned on the framework's
/// surfaces, text, lines, hover and pressed fills and accent (selection, focus and text-selection looks stay the
/// framework's: suite-wide look changes come as a group, UI522), so framework panels, docks, dialogs and controls sit in the same
/// colours as LightCraft's own chrome (the suite default's lighter grey panels and dialogs looked like a different
/// app). One definition per theme for the life of the process, so the framework's token cache keeps its identity.
pub fn framework_theme(kind: ThemeKind) -> Option<Arc<craft::theme::ThemeDef>> {
    static THEMES: std::sync::OnceLock<Vec<Option<Arc<craft::theme::ThemeDef>>>> = std::sync::OnceLock::new();
    let all = THEMES.get_or_init(|| ThemeKind::ALL.iter().map(|&kind| build_framework_theme(kind).map(Arc::new)).collect());
    ThemeKind::ALL.iter().position(|&k| k == kind).and_then(|at| all.get(at)).cloned().flatten()
}

/// The dim behind a modal dialog: the window's colours at about 45%, as LightCraft's dialogs always dimmed it.
pub const SCRIM_ALPHA: u8 = 140;

pub fn build_framework_theme(kind: ThemeKind) -> Option<craft::theme::ThemeDef> {
    use craft::theme::{ColorToken as C, ModeSeeds, Rgba, ThemeId, Variants};
    let base = craft::theme::builtins().iter().find(|theme| theme.id.as_str() == craft::theme::SUITE_DEFAULT)?;
    let t = Tokens::for_kind(kind);
    let mut theme = base.clone();
    theme.id = ThemeId::parse(&format!("lightcraft.{}", kind.id())).ok()?;
    theme.name = format!("Craftone {}", kind.label());
    theme.apps.clear();
    theme.mode_seeds = ModeSeeds::default();
    theme.seeds.neutral = Rgba::from(t.chrome);
    theme.seeds.accent = Rgba::from(t.accent);
    theme.variants = if kind.is_dark() { Variants::DarkOnly } else { Variants::LightOnly };
    let pins = if kind.is_dark() { &mut theme.pins.dark } else { &mut theme.pins.light };
    // (the suite default's own pins stay for every token not set here: its selection and focus looks among them)
    for (token, color) in [
        // the dock's tab strip: a shade darker than the panels, so the shown tab reads as part of its panel
        (C::SurfaceBackground, t.inset),
        (C::SurfaceChrome, t.chrome),
        (C::SurfacePanel, t.chrome),
        (C::SurfaceCanvas, t.canvas),
        (C::SurfaceSunken, t.field),
        (C::SurfaceControl, t.button),
        (C::TextNormal, t.text),
        (C::TextMuted, t.text_label),
        (C::TextFaint, t.text_dim),
        (C::TextDisabled, t.text_disabled),
        (C::LineDivider, t.divider),
        (C::LineBorder, t.field_border),
        (C::LineControlEdge, t.button_border),
        (C::StateHover, t.hover),
        (C::StatePressed, t.pressed),
        (C::AccentSolid, t.accent),
    ] {
        pins.colors.insert(token, Rgba::from(color));
    }
    pins.colors.insert(C::SurfaceScrim, Rgba::BLACK.with_alpha(SCRIM_ALPHA));
    Some(theme)
}

/// The theme `ctx` is styled with (none before the first [`apply_kind`]).
pub fn current(ctx: &egui::Context) -> Option<ThemeKind> {
    ctx.data(|d| d.get_temp::<ThemeKind>(theme_id()))
}

pub fn apply_kind(ctx: &egui::Context, kind: ThemeKind, animation_time: f32) {
    // Keep photo zoom shortcuts from resizing egui itself.
    ctx.options_mut(|o| o.zoom_with_keyboard = false);
    // A mouse wheel notch scrolls 100 points (egui's default 40 took 50+ notches through an open
    // Edit panel; Lightroom moves about this much per notch). Trackpads report points and are
    // unaffected.
    // A modifier-wheel (and the loupe's plain-wheel) zoom notch stays about 1.22x, as it was at 40 points.
    ctx.options_mut(|o| {
        o.input_options.line_scroll_speed = WHEEL_LINE_POINTS;
        o.input_options.scroll_zoom_speed = WHEEL_ZOOM_PER_POINT;
    });
    let t = Tokens::for_kind(kind);
    ctx.data_mut(|d| {
        d.insert_temp(egui::Id::NULL, t);
        d.insert_temp(theme_id(), kind);
    });
    let dark = kind.is_dark();
    let mut v = if dark { Visuals::dark() } else { Visuals::light() };
    v.panel_fill = t.chrome;
    v.window_fill = t.chrome;
    v.extreme_bg_color = t.field;
    v.faint_bg_color = t.inset;
    v.window_stroke = Stroke::new(1.0, t.button_border);
    v.window_corner_radius = CornerRadius::same(6);
    v.menu_corner_radius = CornerRadius::same(6);
    v.selection.bg_fill = t.accent.gamma_multiply(0.6);
    v.selection.stroke = Stroke::new(1.0, t.accent);
    v.override_text_color = Some(t.text_label);
    let (popup, window) = if dark { (140, 160) } else { (50, 60) };
    v.popup_shadow = egui::epaint::Shadow { offset: [0, 4], blur: 16, spread: 0, color: Color32::from_black_alpha(popup) };
    v.window_shadow = egui::epaint::Shadow { offset: [0, 8], blur: 30, spread: 0, color: Color32::from_black_alpha(window) };
    let w = &mut v.widgets;
    // Each widget state's fills, radius and foreground; the borders follow below.
    for (widget, fill) in [
        (&mut w.noninteractive, t.chrome),
        (&mut w.inactive, t.button),
        (&mut w.hovered, t.hover),
        (&mut w.active, t.pressed),
        (&mut w.open, t.hover),
    ] {
        widget.bg_fill = fill;
        widget.weak_bg_fill = fill;
        widget.corner_radius = CornerRadius::same(4);
        widget.fg_stroke = Stroke::new(1.0, t.text_label);
    }
    w.noninteractive.bg_stroke = Stroke::new(1.0, t.divider);
    w.inactive.bg_stroke = Stroke::new(1.0, t.button_border);
    ctx.set_visuals_of(egui::Theme::Dark, v.clone());
    ctx.set_visuals_of(egui::Theme::Light, v);
    ctx.set_theme(if dark { egui::Theme::Dark } else { egui::Theme::Light });
    ctx.all_styles_mut(|s| {
        // Plain labels sense nothing (as framework text doesn't): a selectable label is an egui widget with an id of
        // its own, which the framework's measuring run lays out a second time in the same pass. Labels that should be
        // copyable say so with `Label::selectable(true)`.
        s.interaction.selectable_labels = false;
        s.spacing.item_spacing = egui::vec2(6.0, 4.0);
        s.spacing.button_padding = egui::vec2(8.0, 3.0);
        s.spacing.interact_size.y = 22.0;
        s.text_styles.insert(egui::TextStyle::Body, FontId::proportional(13.0));
        s.text_styles.insert(egui::TextStyle::Button, FontId::proportional(13.0));
        s.text_styles.insert(egui::TextStyle::Small, FontId::proportional(11.0));
        s.text_styles.insert(egui::TextStyle::Heading, FontId::new(16.0, FontFamily::Name(FONT_SEMIBOLD.into())));
        s.animation_time = animation_time;
        // Captions and headings are not text to select (#1885); text meant for copying opts in
        // with `Label::selectable(true)`.
        s.interaction.selectable_labels = false;
    });
}

pub fn palette(ui: &egui::Ui, t: &Tokens) -> crate::Palette {
    crate::Palette {
        cell: t.cell,
        cell_selected: t.cell_selected,
        ring_active: t.ring_active,
        hover: t.hover,
        canvas: t.canvas,
        divider: t.divider,
        inset: t.inset,
        text_dim: t.text_dim,
        skeleton: t.skeleton,
        text: t.text,
        text_label: t.text_label,
        text_disabled: t.text_disabled,
        button: t.button,
        chrome: t.chrome,
        tool_active: t.tool_active,
        accent: t.accent,
        caution: t.caution,
        star: t.star,
        icon: t.icon,
        pick: t.pick,
        reject: t.reject,
        field: t.field,
        ink: if ui.visuals().dark_mode { egui::Color32::from_gray(231) } else { egui::Color32::from_gray(31) },
        bold: t.semibold(12.).family,
    }
}
