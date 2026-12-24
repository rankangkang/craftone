//! Design tokens (colours, sizes, fonts). The surfaces are layered by design (canvas, field, panel,
//! control, hover, pressed), each a clear step from the one below, and the tests in this file hold
//! those relations; everything is our own code.
//!
//! Themes come in two families, picked by the Appearance Mode setting (Settings ▸ Interface):
//! - dark: **Charcoal** (the default dark look) and **Midnight** (near black);
//! - light: **Silver** (light grey chrome) and **Paper** (near white).

use std::sync::Arc;

#[cfg(test)]
use egui::FontId;
use egui::{Color32, FontData, FontDefinitions, FontFamily};

pub const FONT_SEMIBOLD: &str = "semibold";
const WEB_CHINESE_FONT: &str = "web Noto Sans CJK SC";

/// Shared colour-label palette for badges, thumbnail surrounds and feedback.
pub fn label_color(label: lightcraft_catalog::ColorLabel) -> Color32 {
    use lightcraft_workspace_api::filterbar::ColorLabel;
    lightcraft_workspace_ui::theme::label_color(match label {
        lightcraft_catalog::ColorLabel::Red => ColorLabel::Red,
        lightcraft_catalog::ColorLabel::Yellow => ColorLabel::Yellow,
        lightcraft_catalog::ColorLabel::Green => ColorLabel::Green,
        lightcraft_catalog::ColorLabel::Blue => ColorLabel::Blue,
        lightcraft_catalog::ColorLabel::Purple => ColorLabel::Purple,
    })
}

/// A translucent label colour over thumbnail chrome; selection remains brighter.
pub fn label_background(base: Color32, label: Option<lightcraft_catalog::ColorLabel>, selected: bool) -> Color32 {
    label.map_or(base, |l| base.lerp_to_gamma(label_color(l), if selected { 0.32 } else { 0.22 }))
}

/// Label confirmations use a pale colour and dark text, distinct from neutral/error HUDs.
pub fn label_toast_colors(label: lightcraft_catalog::ColorLabel) -> (Color32, Color32) {
    (Color32::WHITE.lerp_to_gamma(label_color(label), 0.3), Color32::from_rgb(36, 24, 24))
}

pub use lightcraft_workspace_ui::theme::{ThemeKind, Tokens};

pub fn install_fonts(ctx: &egui::Context) {
    install_fonts_with_chinese(ctx, None);
}

/// Install the browser's separately downloaded Chinese face alongside the embedded faces,
/// without OS system font fallback (for headless views, scratch contexts, and tests).
pub fn install_fonts_with_chinese(ctx: &egui::Context, chinese: Option<&Arc<FontData>>) {
    let definitions = font_definitions_with_chinese(lightcraft_engine::CRAFT_FONTS, chinese);
    ctx.data_mut(|d| d.insert_temp(installed_fonts_id(), Arc::new(definitions.clone())));
    ctx.set_fonts(definitions);
}

/// Install the app's fonts together with on-demand OS system font fallback (non-WASM) so Indic
/// and other scripts not covered by `CRAFT_FONTS` still render without boxes on desktop.
///
/// `candidates` names the files to try: `SystemCandidates` in the app, a fixed list in tests.
///
/// Note: on-demand faces register asynchronously over a couple of UI passes (and after Linux's
/// fontconfig scan for CJK), because `craft::ui::fonts` does not expose a pending-face query.
#[cfg(not(target_arch = "wasm32"))]
pub fn install_fonts_with_os_fallback(ctx: &egui::Context, chinese: Option<&Arc<FontData>>, candidates: Arc<dyn craft::ui::fonts::FontCandidates>) {
    install_fonts_with_craft_and_os_fallback(ctx, chinese, lightcraft_engine::CRAFT_FONTS, candidates);
}

#[cfg(not(target_arch = "wasm32"))]
fn install_fonts_with_craft_and_os_fallback(
    ctx: &egui::Context,
    chinese: Option<&Arc<FontData>>,
    craft: &'static [lightcraft_engine::CraftFont],
    candidates: Arc<dyn craft::ui::fonts::FontCandidates>,
) {
    use craft::ui::fonts::{OnDemandFonts, han_for_locale};
    let definitions = font_definitions_with_chinese(craft, chinese);
    ctx.data_mut(|d| d.insert_temp(installed_fonts_id(), Arc::new(definitions.clone())));
    ctx.set_fonts(definitions);
    let os_locale = craft::i18n::Region::system();
    let han = han_for_locale(crate::i18n::language().code(), Some(os_locale.time.as_str()));
    OnDemandFonts::new(candidates, han).install(ctx);
}

fn installed_fonts_id() -> egui::Id {
    egui::Id::unique("lightcraft-installed-fonts")
}

/// The framework lays its text out by what it knows of the fonts installed through it: whether a `semibold` family
/// exists (strong text, titles and section headers draw in it, else in the regular face) and the leading face's
/// line height (control and row heights). LightCraft installs its own definitions, which the framework never sees,
/// so its headings drew regular and its rows short. Installing the framework's default stack first records those
/// facts: its proportional face is the same Inter, and its `semibold` family has the same name as
/// [`FONT_SEMIBOLD`]. LightCraft's definitions then replace the stack's faces. (A framework gap: an app with its own
/// font definitions has no call that records them; see the port's framework-gaps.md.)
///
/// Once per context, before a pass (`LightcraftApp::try_install_framework`): inside a pass the framework's install asks
/// for the pass to be run again. LightCraft's own definitions, when they are installed already, go back at once.
pub fn tell_framework_fonts(ctx: &egui::Context) {
    use craft::ui::fonts::{I18nScripts, UiFonts};
    let told = egui::Id::unique("lightcraft-framework-fonts-told");
    if ctx.data(|d| d.get_temp::<bool>(told)).is_some() {
        return;
    }
    ctx.data_mut(|d| d.insert_temp(told, true));
    let _ = UiFonts::new(&I18nScripts).install(ctx);
    if let Some(definitions) = ctx.data(|d| d.get_temp::<Arc<FontDefinitions>>(installed_fonts_id())) {
        ctx.set_fonts(FontDefinitions::clone(&definitions));
    }
}

/// Inter remains the default UI face. Egui's default faces and craft-fonts cover other scripts;
/// the browser's separate Chinese face precedes Japanese faces within the CJK fallback list.
/// On desktop, [`install_fonts_with_os_fallback`] fills in installed system fonts on demand;
/// without OS fallback (web builds, headless views, and tests), CJK text without craft-fonts or
/// that separate face shows boxes.
pub fn font_definitions(craft: &'static [lightcraft_engine::CraftFont]) -> FontDefinitions {
    font_definitions_with_chinese(craft, None)
}

/// The web build keeps the large Simplified Chinese face outside the size-limited WASM module.
/// Prefer it for Chinese UI text, including Traditional Chinese until it has its own face.
pub fn font_definitions_with_chinese(craft: &'static [lightcraft_engine::CraftFont], chinese: Option<&Arc<FontData>>) -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    fonts.font_data.insert("Inter".into(), Arc::new(FontData::from_static(include_bytes!("../../../assets/fonts/Inter-Regular.ttf"))));
    fonts.font_data.insert("Inter-SemiBold".into(), Arc::new(FontData::from_static(include_bytes!("../../../assets/fonts/Inter-SemiBold.ttf"))));
    // Craft-fonts faces in preference order for a family drawn in `style`.
    let fallback = |style: &str| {
        lightcraft_engine::fonts::ui_fallback(craft, crate::i18n::language().script(), style)
            .into_iter()
            .map(craft_font_name)
            .collect::<Vec<String>>()
    };
    let (mut regular, mut bold) = (fallback("Regular"), fallback("Bold"));
    for name in regular.iter().chain(bold.iter()) {
        if let Some(font) = craft.iter().find(|font| &craft_font_name(font) == name) {
            fonts.font_data.insert(name.clone(), Arc::new(FontData::from_static(font.bytes)));
        }
    }
    // A variable face holds every weight in its one file: strong text draws it heavier, from the
    // same bytes. A face with one fixed weight stays as it is.
    for name in &mut bold {
        let Some(font) = craft.iter().find(|font| &craft_font_name(font) == name) else { continue };
        let Some(heavier) = strong_weight(font.bytes) else { continue };
        *name = format!("{name} strong");
        fonts.font_data.insert(name.clone(), Arc::new(heavier));
    }
    let script = crate::i18n::language().script();
    let prefer_chinese = chinese.is_some() && matches!(script, "Hans" | "Hant");
    if let Some(font) = chinese {
        fonts.font_data.insert(WEB_CHINESE_FONT.into(), font.clone());
        if prefer_chinese {
            regular.insert(0, WEB_CHINESE_FONT.into());
            bold.insert(0, WEB_CHINESE_FONT.into());
        } else {
            regular.push(WEB_CHINESE_FONT.into());
            bold.push(WEB_CHINESE_FONT.into());
        }
    }
    let defaults: Vec<String> = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let mut prop = vec!["Inter".to_string()];
    prop.extend(defaults.iter().cloned());
    prop.extend(regular);
    fonts.families.insert(FontFamily::Proportional, prop);
    let mut semi = vec!["Inter-SemiBold".to_string()];
    semi.extend(defaults);
    semi.extend(bold);
    fonts.families.insert(FontFamily::Name(FONT_SEMIBOLD.into()), semi);
    let mono = fonts.families.entry(FontFamily::Monospace).or_default();
    let mut mono_fallback = fallback("Regular");
    if prefer_chinese {
        mono_fallback.insert(0, WEB_CHINESE_FONT.into());
    }
    if chinese.is_some() && !prefer_chinese {
        mono_fallback.push(WEB_CHINESE_FONT.into());
    }
    mono.extend(mono_fallback);
    fonts
}

/// The font families used by this app instance, including the browser's separately loaded face.
pub fn font_credits(chinese_loaded: bool) -> String {
    let mut families = vec!["Inter"];
    for f in lightcraft_engine::CRAFT_FONTS {
        if !families.contains(&f.family) {
            families.push(f.family);
        }
    }
    if chinese_loaded && !families.contains(&"Noto Sans CJK SC") {
        families.push("Noto Sans CJK SC");
    }
    families.join(" / ")
}

/// The weight of strong text in a variable face, to go with Inter SemiBold.
const STRONG_WEIGHT: f32 = 600.0;

/// `bytes` as a face drawn at [`STRONG_WEIGHT`], when it is a variable font whose weight axis goes
/// heavier than the weight it draws at by default. The bytes are borrowed, not copied.
fn strong_weight(bytes: &'static [u8]) -> Option<FontData> {
    let face = FontData::from_static(bytes);
    let axis = face.variation_axes().into_iter().find(|axis| axis.tag.to_be_bytes() == *b"wght")?;
    let weight = STRONG_WEIGHT.min(axis.range.max);
    if weight.partial_cmp(&axis.default) != Some(std::cmp::Ordering::Greater) {
        return None;
    }
    let tweak = egui::FontTweak { coords: egui::epaint::text::VariationCoords::new([(axis.tag, weight)]), ..Default::default() };
    Some(face.tweak(tweak))
}

fn craft_font_name(f: &lightcraft_engine::CraftFont) -> String {
    format!("craft-fonts {} {}", f.family, f.style)
}

pub use lightcraft_workspace_ui::theme::{SCRIM_ALPHA, WHEEL_LINE_POINTS, WHEEL_STRIP_SHARE, WHEEL_ZOOM_PER_POINT, current, framework_theme};

/// Windows only: tell the window its theme again, the first time it has focus. A first theme that
/// reaches a focused window as it comes up changes the title's colour but not the caption's, so
/// with LightCraft dark on a light system the title is white on a light caption (it looks blank),
/// and light on dark is dark on dark, until focus next moves (#3381). The same command repaints
/// the caption once the window is up. A window that opens without focus shows the right colours
/// from the start.
pub fn refresh_window_on_first_focus(ctx: &egui::Context) {
    let done = egui::Id::unique("lightcraft-window-theme-refreshed");
    if !cfg!(target_os = "windows") || !ctx.input(|i| i.focused) || ctx.data(|d| d.get_temp::<bool>(done)).is_some() {
        return;
    }
    ctx.data_mut(|d| d.insert_temp(done, true));
    let theme = match ctx.theme() {
        egui::Theme::Dark => egui::SystemTheme::Dark,
        egui::Theme::Light => egui::SystemTheme::Light,
    };
    ctx.send_viewport_cmd(egui::ViewportCommand::SetTheme(theme));
}

pub fn apply(ctx: &egui::Context) {
    apply_kind(ctx, ThemeKind::default());
}
pub fn apply_kind(ctx: &egui::Context, kind: ThemeKind) {
    lightcraft_workspace_ui::theme::apply_kind(ctx, kind, crate::motion::animation_time(crate::motion::reduced(ctx)));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::button::contrast;
    use crate::i18n::{Locale, set_language};

    /// The selection ring is a mark on the grid: 3:1 or more against what it is drawn over, in
    /// every theme. The active photo's ring reads on the grid and on a selected or unselected
    /// square-grid cell; the other selected photos' ring on the grid.
    #[test]
    fn selection_rings_stand_out_from_the_grid_in_every_theme() {
        for kind in ThemeKind::ALL {
            let t = Tokens::for_kind(kind);
            for (what, surface) in [("grid", t.grid_bg), ("cell", t.cell), ("selected cell", t.cell_selected)] {
                assert!(contrast(t.ring_active, surface) >= 3.0, "{kind:?}: active ring on the {what}: {:.2}", contrast(t.ring_active, surface));
            }
            // the selected ring also sits on a selected cell (square grid, filmstrip), label-tinted or not
            let mut selected_cells = vec![("grid", t.grid_bg), ("selected cell", t.cell_selected)];
            for label in lightcraft_catalog::ColorLabel::ALL {
                selected_cells.push(("labelled selected cell", label_background(t.cell_selected, Some(label), true)));
            }
            for (what, surface) in selected_cells {
                assert!(
                    contrast(t.ring_selected, surface) >= 3.0,
                    "{kind:?}: selected ring on the {what}: {:.2}",
                    contrast(t.ring_selected, surface)
                );
            }
            // the thin inner line of the active ring is the ring's opposite: it parts the ring from the photo's edge
            assert!(contrast(t.ring_inner, t.ring_active) >= 3.0, "{kind:?}: inner line against the active ring");
        }
    }

    /// `a` is lighter than `b` (contrast against black rises with luminance).
    fn lighter(a: Color32, b: Color32) -> bool {
        contrast(a, Color32::BLACK) > contrast(b, Color32::BLACK)
    }

    /// #5668, #5667: text reaches 4.5:1 on every surface it is written on (panels, cells, insets,
    /// fields, buttons in rest and hover, the selected cell and the active tool), in every theme,
    /// so dim secondary text stays readable. Text and labels also read on a pressed button.
    #[test]
    fn text_is_legible_on_every_surface_in_every_theme() {
        for kind in ThemeKind::ALL {
            let t = Tokens::for_kind(kind);
            let surfaces = [
                ("chrome", t.chrome),
                ("cell", t.cell),
                ("inset", t.inset),
                ("field", t.field),
                ("button", t.button),
                ("hover", t.hover),
                ("selected cell", t.cell_selected),
                ("active tool", t.tool_active),
            ];
            for (name, ink) in [("text", t.text), ("text_label", t.text_label), ("text_dim", t.text_dim)] {
                for (what, surface) in surfaces {
                    let ratio = contrast(ink, surface);
                    assert!(ratio >= 4.5, "{kind:?}: {name} on {what}: {ratio:.2}");
                }
            }
            for (name, ink) in [("text", t.text), ("text_label", t.text_label)] {
                let ratio = contrast(ink, t.pressed);
                assert!(ratio >= 4.5, "{kind:?}: {name} on pressed: {ratio:.2}");
            }
        }
    }

    /// #5667: a control is a clear step off the panel it sits on, in every theme, and the
    /// surfaces layer: dark themes rise from the canvas to the pressed fill; light themes keep
    /// the panel under the canvas and the field above the panel, with its border.
    #[test]
    fn controls_are_a_clear_step_off_their_panel_in_every_theme() {
        const STEP: f32 = 1.12;
        for kind in ThemeKind::ALL {
            let t = Tokens::for_kind(kind);
            let (on_chrome, on_hover) = (contrast(t.button, t.chrome), contrast(t.button, t.hover));
            assert!(on_chrome >= STEP, "{kind:?}: button off the panel: {on_chrome:.2}");
            assert!(on_hover >= STEP, "{kind:?}: button off hover: {on_hover:.2}");
            if kind.is_dark() {
                let stack = [("canvas", t.canvas), ("chrome", t.chrome), ("button", t.button), ("hover", t.hover), ("pressed", t.pressed)];
                for pair in stack.windows(2) {
                    let ((below, under), (above, over)) = (pair[0], pair[1]);
                    assert!(lighter(over, under), "{kind:?}: {above} is not lighter than {below}");
                }
            } else {
                assert!(lighter(t.chrome, t.canvas), "{kind:?}: chrome is not lighter than canvas");
                assert!(lighter(t.field, t.chrome), "{kind:?}: field is not lighter than chrome");
                let ratio = contrast(t.field_border, t.field);
                assert!(ratio >= 1.3, "{kind:?}: the field's border barely shows: {ratio:.2}");
            }
        }
    }

    /// #5667: the surfaces a control or a row is drawn on stay a visible step off their panel and
    /// off the control, in every theme: a button on a scope card (the card is a field), the
    /// selected cell (the Library's selected row in the dark themes), and, in the dark themes, the
    /// inset (Library row hover, mask tiles, flyout rows).
    #[test]
    fn inset_and_card_surfaces_stay_visible_in_every_theme() {
        const STEP: f32 = 1.1;
        for kind in ThemeKind::ALL {
            let t = Tokens::for_kind(kind);
            let on_card = contrast(t.button, t.field);
            assert!(on_card >= STEP, "{kind:?}: a button on a scope card: {on_card:.2}");
            // strips filled with the canvas (filter chips, the preview-only notice) outline their
            // text buttons, because Paper's button fill is within 1.01:1 of its canvas
            let outline = contrast(t.button_border, t.canvas);
            assert!(outline >= 1.3, "{kind:?}: the outline of a button on the canvas: {outline:.2}");
            let cell = contrast(t.cell_selected, t.chrome);
            assert!(cell >= STEP, "{kind:?}: the selected cell off the panel: {cell:.2}");
            if kind.is_dark() {
                let inset = contrast(t.inset, t.chrome);
                assert!(inset >= STEP, "{kind:?}: the inset off the panel: {inset:.2}");
            }
        }
    }

    /// #5667: hover and pressed are two different fills, in every theme.
    #[test]
    fn hover_and_pressed_differ_in_every_theme() {
        for kind in ThemeKind::ALL {
            let t = Tokens::for_kind(kind);
            let ratio = contrast(t.hover, t.pressed);
            assert!(ratio >= 1.2, "{kind:?}: hover against pressed: {ratio:.2}");
        }
    }

    /// #5667: the active tool is tinted with a hue, where a pressed button is grey, and its
    /// icon still reads on it, in every theme.
    #[test]
    fn the_active_tool_is_tinted_not_pressed_in_every_theme() {
        let spread = |c: Color32| c.r().max(c.g()).max(c.b()) - c.r().min(c.g()).min(c.b());
        for kind in ThemeKind::ALL {
            let t = Tokens::for_kind(kind);
            assert_ne!(t.tool_active, t.pressed, "{kind:?}: the active tool looks pressed");
            assert!(spread(t.tool_active) >= 16, "{kind:?}: the active tool has no hue: {}", spread(t.tool_active));
            assert_eq!(spread(t.pressed), 0, "{kind:?}: the pressed fill is not grey");
            // the active tool's glyph is painted in `pick`, not `icon`
            let ratio = contrast(t.pick, t.tool_active);
            assert!(ratio >= 3.0, "{kind:?}: the glyph on the active tool: {ratio:.2}");
        }
    }

    /// #5667: the tool strip's glyphs reach 3:1 as they are drawn (the icon on the bare panel at
    /// rest, the brighter glyph on the translucent hover plate when hovered or pressed), and the
    /// keyboard focus ring reaches 3:1 on the panel and on a control at rest, hovered and
    /// pressed, in every theme.
    #[test]
    fn icons_and_focus_rings_read_on_every_control_state() {
        for kind in ThemeKind::ALL {
            let t = Tokens::for_kind(kind);
            // the icon button's plate: clear at rest, the hover fill at 70 % over the panel when hovered or pressed
            let plate = t.chrome.lerp_to_gamma(t.hover, 0.7);
            let icon = contrast(t.icon, t.chrome);
            assert!(icon >= 3.0, "{kind:?}: icon on the panel: {icon:.2}");
            let hovered = contrast(t.text, plate);
            assert!(hovered >= 3.0, "{kind:?}: hovered glyph on its plate: {hovered:.2}");
            for (what, surface) in [("panel", t.chrome), ("button", t.button), ("hover", t.hover), ("pressed", t.pressed)] {
                let ring = contrast(t.focus, surface);
                assert!(ring >= 3.0, "{kind:?}: focus ring on {what}: {ring:.2}");
            }
        }
    }

    /// The `SetTheme(Light)` commands one frame of `ctx` sends the window, with or without
    /// [`refresh_window_on_first_focus`] in it.
    #[cfg(target_os = "windows")]
    fn light_theme_commands(ctx: &egui::Context, focused: bool, refresh: bool) -> usize {
        let raw = egui::RawInput { focused, ..Default::default() };
        let mut out = ctx.run_ui(raw, |ui| {
            if refresh {
                refresh_window_on_first_focus(ui.ctx());
            }
        });
        out.textures_delta.clear();
        let commands = out.viewport_output.remove(&egui::ViewportId::ROOT).map(|v| v.commands).unwrap_or_default();
        commands.iter().filter(|c| matches!(c, egui::ViewportCommand::SetTheme(egui::SystemTheme::Light))).count()
    }

    /// #3381: egui sends the theme with the first frame, and the window hears it once more the
    /// first time it has focus, not on every later focus.
    #[cfg(target_os = "windows")]
    #[test]
    fn the_window_hears_its_theme_again_the_first_time_it_has_focus() {
        let ctx = egui::Context::default();
        apply_kind(&ctx, ThemeKind::Silver);
        let sent = |focused: bool| light_theme_commands(&ctx, focused, true);
        assert_eq!(sent(false), 1, "egui's own, with the first frame");
        assert_eq!(sent(false), 0, "no focus yet");
        assert_eq!(sent(true), 1, "the first frame with focus");
        assert_eq!(sent(true), 0, "still focused");
        assert_eq!(sent(false), 0, "focus lost");
        assert_eq!(sent(true), 0, "focus back: Windows repaints this by itself");
    }

    /// #3381: a window that has focus from its very first frame hears the theme once more in that
    /// frame, on top of egui's own command. (In the app the first frame never gets here: `ui`
    /// returns before the fonts are ready, so egui's command always goes a frame earlier.)
    #[cfg(target_os = "windows")]
    #[test]
    fn a_window_focused_from_its_first_frame_hears_its_theme_again_in_that_frame() {
        let first_frame = |refresh: bool| {
            let ctx = egui::Context::default();
            apply_kind(&ctx, ThemeKind::Silver);
            light_theme_commands(&ctx, true, refresh)
        };
        assert_eq!(first_frame(true), first_frame(false) + 1);
    }

    /// The framework draws its panels, docks and dialogs in LightCraft's own colours in every theme (the suite
    /// default's lighter grey looked like another app), and one definition per theme keeps the token cache's identity.
    #[test]
    fn the_framework_theme_carries_lightcraft_colours_in_every_theme() {
        use craft::theme::{ColorToken, Rgba};
        for kind in ThemeKind::ALL {
            let theme = framework_theme(kind).expect("a framework theme");
            let t = Tokens::for_kind(kind);
            let pins = if kind.is_dark() { &theme.pins.dark } else { &theme.pins.light };
            for (token, color) in [(ColorToken::SurfacePanel, t.chrome), (ColorToken::TextNormal, t.text), (ColorToken::AccentSolid, t.accent)] {
                assert_eq!(pins.get(token), Some(Rgba::from(color)), "{kind:?}: {}", token.path());
            }
            assert_eq!(pins.get(ColorToken::SurfaceScrim).map(Rgba::a), Some(SCRIM_ALPHA), "{kind:?}: one dim behind every dialog");
            assert!(Arc::ptr_eq(&theme, &framework_theme(kind).expect("a framework theme")), "{kind:?}");
        }
    }

    /// Every theme scrolls 100 points a wheel notch, and a zoom notch stays egui's stock ~1.22x
    /// (`exp(40 / 200)`) instead of growing with the longer scroll.
    #[test]
    fn a_wheel_notch_scrolls_further_but_zooms_as_before_in_every_theme() {
        for kind in [ThemeKind::Charcoal, ThemeKind::Midnight, ThemeKind::Silver, ThemeKind::Paper] {
            let ctx = egui::Context::default();
            apply_kind(&ctx, kind);
            let (line, zoom) = ctx.options(|o| (o.input_options.line_scroll_speed, o.input_options.scroll_zoom_speed));
            assert_eq!(line, WHEEL_LINE_POINTS, "{kind:?}");
            assert!(((zoom * line).exp() - (40.0_f32 / 200.0).exp()).abs() < 1e-4, "{kind:?}: a notch zooms {}", (zoom * line).exp());
        }
    }

    /// Drag the pointer across `label` from end to end, press Copy, and return what egui copied.
    fn drag_and_copy(label: impl Fn() -> egui::Label) -> Option<String> {
        let ctx = egui::Context::default();
        apply_kind(&ctx, ThemeKind::default());
        let frame = |events: Vec<egui::Event>| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400.0, 200.0))),
                events,
                ..Default::default()
            };
            let mut rect = egui::Rect::NOTHING;
            let mut out = ctx.run_ui(input, |ui| rect = ui.add(label()).rect);
            out.textures_delta.clear();
            (out.platform_output.commands, rect)
        };
        let (_, rect) = frame(vec![]);
        let (from, to) = (rect.left_center() + egui::vec2(1.0, 0.0), rect.right_center() - egui::vec2(1.0, 0.0));
        let button =
            |pos, pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
        let mut commands = Vec::new();
        for events in [
            vec![egui::Event::PointerMoved(from)],
            vec![button(from, true)],
            vec![egui::Event::PointerMoved(to)],
            vec![button(to, false)],
            vec![egui::Event::Copy],
        ] {
            commands.extend(frame(events).0);
        }
        commands.into_iter().find_map(|c| if let egui::OutputCommand::CopyText(text) = c { Some(text) } else { None })
    }

    /// #1885: a panel caption is not text to select, as in Lightroom; text a dialog offers for
    /// copying (a path) opts in and still copies.
    #[test]
    fn static_labels_cannot_be_drag_selected_but_opted_in_text_can() {
        assert_eq!(drag_and_copy(|| egui::Label::new("Exposure")), None, "a plain label was selected and copied");
        assert_eq!(drag_and_copy(|| egui::Label::new("/Users/me/Pictures").selectable(true)).as_deref(), Some("/Users/me/Pictures"));
    }

    /// #736: the release input must carry Thai, not silently skip the check with an older pin.
    /// Exercise the Thai characters of the reported folder name through every egui family.
    #[test]
    fn thai_folder_name_has_glyphs_in_every_ui_family() {
        folder_name_has_glyphs_in_every_ui_family("Thai", "Studio34 ถ่ายภาพงานแต่งงาน");
    }

    /// #1915: Hebrew folder names drew as boxes. The release input carries Noto Sans Hebrew, and
    /// every egui family reaches it (letters, final forms, maqaf, geresh and gershayim, niqqud).
    /// No ₪ here: Inter and Hack draw it before the Hebrew face, and Hack also holds monospace's
    /// replacement glyph, where `has_glyph` answers false (the engine test checks ₪ in the face).
    #[test]
    fn hebrew_folder_name_has_glyphs_in_every_ui_family() {
        folder_name_has_glyphs_in_every_ui_family("Hebr", "תמונות טנזניה 2024 ךםןףץ ־ ׳ ״ שָׁלוֹם");
    }

    /// The craft-fonts face for `script` is in every UI family and draws the non-ASCII
    /// characters of `name` in each of them.
    fn folder_name_has_glyphs_in_every_ui_family(script: &str, name: &str) {
        if lightcraft_engine::CRAFT_FONTS.is_empty() {
            lightcraft_testkit::skip!(Fonts, "built without CRAFT_FONTS_DIR: no craft-fonts to check");
            return;
        }
        let face = lightcraft_engine::CRAFT_FONTS.iter().find(|f| f.covers(script)).unwrap_or_else(|| panic!("font input includes {script}"));
        set_language(Locale::En);
        let definitions = font_definitions(lightcraft_engine::CRAFT_FONTS);
        let face_name = craft_font_name(face);
        assert!(definitions.font_data.contains_key(&face_name));
        // (The strong family has the face's heavier twin instead when it is a variable font.)
        let strong = format!("{face_name} strong");
        for family in [FontFamily::Proportional, FontFamily::Name(FONT_SEMIBOLD.into()), FontFamily::Monospace] {
            let names = definitions.families.get(&family).expect("UI font family");
            assert!(names.contains(&face_name) || (family == semibold_family() && names.contains(&strong)), "{family:?} falls back on {face_name}");
        }
        let ctx = egui::Context::default();
        ctx.set_fonts(definitions);
        let mut frame = ctx.run_ui(egui::RawInput::default(), |_| {});
        frame.textures_delta.clear();
        ctx.fonts_mut(|fonts| {
            for family in [FontFamily::Proportional, FontFamily::Name(FONT_SEMIBOLD.into()), FontFamily::Monospace] {
                let id = FontId::new(13.0, family);
                // Check the non-ASCII portion; egui 0.36's has_glyph reports false for characters
                // in the replacement glyph's own face (including normal monospace Latin).
                for ch in name.chars().filter(|ch| !ch.is_ascii()) {
                    assert!(fonts.has_glyph(&id, ch), "{id:?} has {ch} (U+{:04X})", ch as u32);
                }
            }
        });
    }

    #[test]
    fn native_chinese_face_falls_back_after_default_faces() {
        static FACES: &[lightcraft_engine::CraftFont] = &[
            lightcraft_engine::CraftFont {
                family: "BIZ UDPGothic",
                style: "Regular",
                scripts: &["Jpan", "Latn"],
                bytes: include_bytes!("../../../assets/fonts/Inter-Regular.ttf"),
            },
            lightcraft_engine::CraftFont {
                family: "Noto Sans CJK SC",
                style: "Regular",
                scripts: &["Hans", "Latn"],
                bytes: include_bytes!("../../../assets/fonts/Inter-Regular.ttf"),
            },
        ];
        set_language(Locale::ZhHans);
        let definitions = font_definitions(FACES);
        let defaults = FontDefinitions::default();
        let default_prop = defaults.families.get(&FontFamily::Proportional).expect("default proportional fonts");
        let chinese = "craft-fonts Noto Sans CJK SC Regular";
        for (family, primary) in [(FontFamily::Proportional, "Inter"), (FontFamily::Name(FONT_SEMIBOLD.into()), "Inter-SemiBold")] {
            let names = definitions.families.get(&family).expect("UI font family");
            assert_eq!(names.first().map(String::as_str), Some(primary));
            assert_eq!(names.get(1), default_prop.first());
            assert!(names.iter().position(|name| name == chinese).is_some_and(|position| position > default_prop.len()));
        }
        let mono = definitions.families.get(&FontFamily::Monospace).expect("monospace font family");
        let default_mono = defaults.families.get(&FontFamily::Monospace).expect("default monospace fonts");
        assert_eq!(mono.first(), default_mono.first());
        assert!(mono.iter().position(|name| name == chinese).is_some_and(|position| position >= default_mono.len()));
        set_language(Locale::En);
    }

    #[test]
    fn separate_web_chinese_face_is_available_in_every_ui_family() {
        // Simulate the WASM build, which embeds only the Japanese face. The Chinese face arrives
        // as a separate file and must precede that face when the UI uses Chinese.
        static JAPANESE: &[lightcraft_engine::CraftFont] = &[lightcraft_engine::CraftFont {
            family: "BIZ UDPGothic",
            style: "Regular",
            scripts: &["Jpan", "Latn"],
            bytes: include_bytes!("../../../assets/fonts/Inter-Regular.ttf"),
        }];
        let embedded = lightcraft_engine::CRAFT_FONTS.iter().find(|font| font.family == "Noto Sans CJK SC" && font.style == "Regular");
        let fallback: &'static [u8] = include_bytes!("../../../assets/fonts/Inter-Regular.ttf");
        let source = embedded.map_or(fallback, |font| font.bytes);
        let chinese = Arc::new(FontData::from_static(source));
        set_language(Locale::ZhHans);
        let definitions = font_definitions_with_chinese(JAPANESE, Some(&chinese));
        let default_count = FontDefinitions::default().families.get(&FontFamily::Proportional).map_or(0, Vec::len);
        for (family, primary) in [(FontFamily::Proportional, "Inter"), (FontFamily::Name(FONT_SEMIBOLD.into()), "Inter-SemiBold")] {
            let names = definitions.families.get(&family).expect("UI font family");
            assert_eq!(names.first().map(String::as_str), Some(primary));
            assert_eq!(names.get(1 + default_count).map(String::as_str), Some(WEB_CHINESE_FONT));
        }
        assert!(definitions.families.get(&FontFamily::Monospace).is_some_and(|names| names.contains(&WEB_CHINESE_FONT.to_string())));

        if embedded.is_some() {
            let ctx = egui::Context::default();
            ctx.set_fonts(definitions);
            let mut frame = ctx.run_ui(egui::RawInput::default(), |_| {});
            frame.textures_delta.clear();
            ctx.fonts_mut(|fonts| {
                for family in [FontFamily::Proportional, FontFamily::Name(FONT_SEMIBOLD.into()), FontFamily::Monospace] {
                    let id = FontId::new(13.0, family);
                    assert!("简体中文字".chars().all(|ch| fonts.has_glyph(&id, ch)), "{id:?}");
                }
            });
        }

        set_language(Locale::Ja);
        let japanese = font_definitions_with_chinese(JAPANESE, Some(&chinese));
        let names = japanese.families.get(&FontFamily::Proportional).expect("proportional fonts");
        assert_eq!(names.get(1 + default_count).map(String::as_str), Some("craft-fonts BIZ UDPGothic Regular"));
        assert_eq!(names.get(2 + default_count).map(String::as_str), Some(WEB_CHINESE_FONT));
        set_language(Locale::En);
    }

    const ARABIC_WORD: &str = "الصور";

    fn semibold_family() -> FontFamily {
        FontFamily::Name(FONT_SEMIBOLD.into())
    }

    /// The width of `text` in `family` at the body size, and the ink its glyphs put in the font
    /// atlas (summed coverage), with `definitions` installed.
    fn width_and_ink(definitions: FontDefinitions, text: &str, family: FontFamily) -> (f32, u64) {
        let ctx = egui::Context::default();
        ctx.set_fonts(definitions);
        let mut frame = ctx.run_ui(egui::RawInput::default(), |_| {});
        frame.textures_delta.clear();
        ctx.fonts_mut(|fonts| {
            let galley = fonts.layout_no_wrap(text.into(), FontId::new(13.0, family), Color32::WHITE);
            let atlas = fonts.image();
            let mut ink = 0_u64;
            for glyph in galley.rows.iter().flat_map(|row| row.glyphs.iter()) {
                let (min, max) = (glyph.uv_rect.min, glyph.uv_rect.max);
                for y in min[1]..max[1] {
                    for x in min[0]..max[0] {
                        ink += u64::from(atlas[(usize::from(x), usize::from(y))].a());
                    }
                }
            }
            (galley.size().x, ink)
        })
    }

    /// The craft-fonts face for Arabic, when it is a variable font with a weight axis.
    fn variable_arabic_face() -> Option<&'static lightcraft_engine::CraftFont> {
        let face = lightcraft_engine::CRAFT_FONTS.iter().find(|font| font.covers("Arab"))?;
        FontData::from_static(face.bytes).variation_axes().iter().any(|axis| axis.tag.to_be_bytes() == *b"wght").then_some(face)
    }

    /// Strong text in a script whose fallback face is a variable font is really heavier: an Arabic
    /// tab name used to be drawn at regular weight beside a bold Latin one.
    #[test]
    fn strong_arabic_text_is_heavier_than_regular_with_a_variable_face() {
        // Given a build with craft-fonts whose Arabic face has a weight axis
        if variable_arabic_face().is_none() {
            eprintln!("skipped: built without a variable-weight craft-fonts face for Arabic");
            return;
        }
        set_language(Locale::En);
        // When an Arabic word is laid out regular and strong at the same size
        let (regular_width, regular_ink) = width_and_ink(font_definitions(lightcraft_engine::CRAFT_FONTS), ARABIC_WORD, FontFamily::Proportional);
        let (strong_width, strong_ink) = width_and_ink(font_definitions(lightcraft_engine::CRAFT_FONTS), ARABIC_WORD, semibold_family());
        eprintln!("{ARABIC_WORD}: regular {regular_width} px, ink {regular_ink}; strong {strong_width} px, ink {strong_ink}");
        // Then the strong one is wider and puts down more ink
        assert!(strong_width > regular_width, "strong Arabic is wider than regular: strong {strong_width} px, regular {regular_width} px");
        assert!(strong_ink as f64 > regular_ink as f64 * 1.05, "strong Arabic has more ink than regular: strong {strong_ink}, regular {regular_ink}");
    }

    /// The heavier face is for strong text only: regular and monospace text keep the face as the
    /// font file has it, and Latin text keeps Inter in both weights.
    #[test]
    fn regular_text_and_latin_are_unchanged_by_the_strong_variable_face() {
        // Given a build with craft-fonts whose Arabic face has a weight axis
        let Some(arabic) = variable_arabic_face() else {
            eprintln!("skipped: built without a variable-weight craft-fonts face for Arabic");
            return;
        };
        set_language(Locale::En);
        // When the UI builds its fonts
        let definitions = font_definitions(lightcraft_engine::CRAFT_FONTS);
        // Then the regular Arabic face is the font file untouched, and the only Arabic face of
        // the regular and monospace families
        let name = craft_font_name(arabic);
        assert_eq!(definitions.font_data.get(&name).map(|data| &data.tweak), Some(&egui::FontTweak::default()));
        let plain_weight = egui::epaint::text::VariationCoords::default();
        for family in [FontFamily::Proportional, FontFamily::Monospace] {
            let names = definitions.families.get(&family).expect("UI font family");
            assert!(names.contains(&name), "{family:?} falls back on {name}");
            for other in names.iter().filter(|other| **other != name) {
                let coords = definitions.font_data.get(other).map(|data| data.tweak.coords.clone()).unwrap_or_default();
                assert_eq!(coords, plain_weight, "{family:?}: {other} is drawn at the weight its file has");
            }
        }
        // And regular Arabic text is as wide as with that face alone after Inter
        let mut plain = FontDefinitions::default();
        plain.font_data.insert("Inter".into(), Arc::new(FontData::from_static(include_bytes!("../../../assets/fonts/Inter-Regular.ttf"))));
        plain.font_data.insert("Arabic".into(), Arc::new(FontData::from_static(arabic.bytes)));
        plain.families.insert(FontFamily::Proportional, vec!["Inter".into(), "Arabic".into()]);
        let (width, ink) = width_and_ink(definitions.clone(), ARABIC_WORD, FontFamily::Proportional);
        assert_eq!((width, ink), width_and_ink(plain, ARABIC_WORD, FontFamily::Proportional));
        // And Latin text, strong and regular, is as it is without craft-fonts
        for family in [FontFamily::Proportional, semibold_family()] {
            assert_eq!(
                width_and_ink(definitions.clone(), "Library", family.clone()),
                width_and_ink(font_definitions(&[]), "Library", family.clone()),
                "{family:?}"
            );
        }
        let (regular, _) = width_and_ink(definitions.clone(), "Library", FontFamily::Proportional);
        let (strong, _) = width_and_ink(definitions, "Library", semibold_family());
        assert!(strong > regular, "strong Latin stays wider than regular: {strong} px, {regular} px");
    }

    /// A face with one fixed weight is registered once: nothing heavier can be asked of it. Without
    /// craft-fonts there is nothing to register at all.
    #[test]
    fn a_static_face_has_no_strong_twin() {
        // Given a face without a weight axis for another script
        static FACES: &[lightcraft_engine::CraftFont] = &[lightcraft_engine::CraftFont {
            family: "Static Sans",
            style: "Regular",
            scripts: &["Thai"],
            bytes: include_bytes!("../../../assets/fonts/Inter-Regular.ttf"),
        }];
        set_language(Locale::En);
        for craft in [FACES, &[]] {
            // When the UI builds its fonts
            let definitions = font_definitions(craft);
            // Then no face is drawn at another weight than its file has, and the strong family
            // holds what the regular one does after Inter
            assert!(definitions.font_data.values().all(|data| data.tweak.coords == egui::epaint::text::VariationCoords::default()));
            let regular = definitions.families.get(&FontFamily::Proportional).expect("regular family");
            let strong = definitions.families.get(&semibold_family()).expect("strong family");
            assert_eq!(regular.get(1..), strong.get(1..));
            assert_eq!(definitions.font_data.len(), FontDefinitions::default().font_data.len() + 2 + craft.len());
        }
    }

    /// A fixed "system": one font file, offered for one script. The fallback then behaves the same
    /// on every host, whatever fonts it has installed.
    #[cfg(not(target_arch = "wasm32"))]
    struct OneFile {
        script: &'static str,
        file: std::path::PathBuf,
    }

    #[cfg(not(target_arch = "wasm32"))]
    impl craft::ui::fonts::FontCandidates for OneFile {
        fn files(&self, script: &str, _han: Option<craft::i18n::Han>) -> Vec<std::path::PathBuf> {
            if script == self.script { vec![self.file.clone()] } else { vec![] }
        }
        fn covers(&self, data: &[u8], c: char) -> Option<u32> {
            craft::ui::fonts::SystemCandidates.covers(data, c)
        }
    }

    /// With the OS fallback installed via [`install_fonts_with_craft_and_os_fallback`] and no
    /// embedded `CRAFT_FONTS`, Hindi text starts uncovered and loads a Devanagari face from the
    /// fallback's candidates on demand, so it renders without missing-glyph boxes in every UI font
    /// family. The candidate is craft-fonts' Devanagari face written to a file, so the assertions
    /// run on every host with craft-fonts, not only on hosts with a Devanagari system font.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn hindi_renders_without_boxes_even_without_craft_fonts() {
        use craft::ui::fonts::on_demand_registered;
        let Some(face) = lightcraft_engine::CRAFT_FONTS.iter().find(|f| f.covers("Deva")) else {
            lightcraft_testkit::skip!(Fonts, "no Devanagari face in craft-fonts to offer as a system font");
            return;
        };
        let file = std::env::temp_dir().join(format!("lightcraft-os-fallback-deva-{}.ttf", std::process::id()));
        std::fs::write(&file, face.bytes).expect("write the Devanagari face");
        let candidates = OneFile { script: "Deva", file: file.clone() };
        set_language(Locale::En);
        let ctx = egui::Context::default();
        install_fonts_with_craft_and_os_fallback(&ctx, None, &[], Arc::new(candidates));
        let text = "नमस्ते दुनिया";
        let families = [FontFamily::Proportional, FontFamily::Name(FONT_SEMIBOLD.into()), FontFamily::Monospace];
        // Pass 1 initializes egui's fonts; OnDemandFonts skips this pass (`skip_pass`), so
        // Devanagari has no glyphs yet and no on-demand face is registered.
        let mut frame = ctx.run_ui(egui::RawInput::default(), |_| {});
        frame.textures_delta.clear();
        assert!(on_demand_registered(&ctx).is_empty(), "no OS face registered before drawing Hindi");
        ctx.fonts_mut(|fonts| {
            for family in &families {
                let id = FontId::new(13.0, family.clone());
                for ch in text.chars().filter(|ch| !ch.is_ascii()) {
                    assert!(!fonts.has_glyph(&id, ch), "{id:?} unexpectedly covered {ch} (U+{:04X}) before OS fallback", ch as u32);
                }
            }
        });
        let all_covered = || {
            ctx.fonts_mut(|fonts| {
                families.iter().all(|family| {
                    let id = FontId::new(13.0, family.clone());
                    text.chars().filter(|ch| !ch.is_ascii()).all(|ch| fonts.has_glyph(&id, ch))
                })
            })
        };
        for _ in 0..10 {
            let mut frame = ctx.run_ui(egui::RawInput::default(), |ui| {
                ui.label(text);
            });
            frame.textures_delta.clear();
            if all_covered() {
                break;
            }
        }
        let registered = on_demand_registered(&ctx);
        let _ = std::fs::remove_file(&file);
        assert!(registered.iter().any(|(_, path, _)| *path == file), "OS fallback registered the offered face: {registered:?}");
        ctx.fonts_mut(|fonts| {
            for family in &families {
                let id = FontId::new(13.0, family.clone());
                for ch in text.chars().filter(|ch| !ch.is_ascii()) {
                    assert!(fonts.has_glyph(&id, ch), "{id:?} has {ch} (U+{:04X})", ch as u32);
                }
            }
        });
    }
}
