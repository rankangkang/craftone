//! Slideshow settings snapshots, validation, preview merges and command adaptation.

use lightcraft_engine::Session;
use lightcraft_engine::export::Anchor as EngineAnchor;
use lightcraft_engine::slide::SlideSettings as EngineSlideSettings;
use lightcraft_engine::slide_overlay as engine_overlay;
use lightcraft_engine::slide_template::SlideLook as EngineSlideLook;
use lightcraft_engine::slide_title as engine_title;
use lightcraft_engine::slideshow::PlaybackSettings as EnginePlaybackSettings;
use lightcraft_workspace_api::settings::{
    Anchor, IdentityPlate, LayoutAction, LayoutSliderKey, MAX_TEXTS, OverlayAction, OverlayEdit, OverlaySettings, Placement, PlateField,
    PlaybackAction, PlaybackKey, PlaybackSettings, RatingStars, RelativeTo, SlideAspect, SlideSettings, SlideTitle, SlideshowExportFormat,
    SlideshowLook, StarsField, TemplateAction, TemplateEntry, TemplateListing, TemplatePreview, TextChange, TextOverlay, TextShadow, TitleAction,
    TitleContent, TitleScreen, TitleSettings, ValueStep, Watermark, WatermarkField,
};
use serde_json::{Value, json};

use super::Command;

fn anchor(anchor: EngineAnchor) -> Anchor {
    match anchor {
        EngineAnchor::TopLeft => Anchor::TopLeft,
        EngineAnchor::Top => Anchor::Top,
        EngineAnchor::TopRight => Anchor::TopRight,
        EngineAnchor::Left => Anchor::Left,
        EngineAnchor::Center => Anchor::Center,
        EngineAnchor::Right => Anchor::Right,
        EngineAnchor::BottomLeft => Anchor::BottomLeft,
        EngineAnchor::Bottom => Anchor::Bottom,
        EngineAnchor::BottomRight => Anchor::BottomRight,
    }
}

fn relative_to(value: engine_overlay::RelativeTo) -> RelativeTo {
    match value {
        engine_overlay::RelativeTo::Slide => RelativeTo::Slide,
        engine_overlay::RelativeTo::Photo => RelativeTo::Photo,
    }
}

fn placement(value: &engine_overlay::Placement) -> Placement {
    Placement { anchor: anchor(value.anchor), offset_x: value.offset_x, offset_y: value.offset_y, relative_to: relative_to(value.relative_to) }
}

/// Convert engine playback settings to the engine-free snapshot.
pub fn playback_from_engine(value: &EnginePlaybackSettings) -> PlaybackSettings {
    PlaybackSettings {
        slide_duration: value.slide_duration,
        fade_duration: value.fade_duration,
        fade_color: value.fade_color,
        random_order: value.random_order,
        repeat: value.repeat,
        prepare_previews: value.prepare_previews,
        manual: value.manual,
        pan_and_zoom: value.pan_and_zoom,
        pan_and_zoom_amount: value.pan_and_zoom_amount,
    }
}

fn playback_to_engine(value: &PlaybackSettings) -> EnginePlaybackSettings {
    EnginePlaybackSettings {
        slide_duration: value.slide_duration,
        fade_duration: value.fade_duration,
        fade_color: value.fade_color,
        random_order: value.random_order,
        repeat: value.repeat,
        prepare_previews: value.prepare_previews,
        manual: value.manual,
        pan_and_zoom: value.pan_and_zoom,
        pan_and_zoom_amount: value.pan_and_zoom_amount,
    }
}

/// Convert engine slide layout settings to the engine-free snapshot.
pub fn layout_from_engine(value: &EngineSlideSettings) -> SlideSettings {
    SlideSettings {
        margin_left: value.margin_left,
        margin_right: value.margin_right,
        margin_top: value.margin_top,
        margin_bottom: value.margin_bottom,
        link_margins: value.link_margins,
        show_guides: value.show_guides,
        aspect: SlideAspect::parse(value.aspect.id()).unwrap_or_default(),
        zoom_to_fill: value.zoom_to_fill,
        stroke_border: value.stroke_border,
        stroke_color: value.stroke_color,
        stroke_width: value.stroke_width,
        cast_shadow: value.cast_shadow,
        shadow_opacity: value.shadow_opacity,
        shadow_offset: value.shadow_offset,
        shadow_radius: value.shadow_radius,
        shadow_angle: value.shadow_angle,
        backdrop_color: value.backdrop_color,
        color_wash: value.color_wash,
        wash_color: value.wash_color,
        wash_opacity: value.wash_opacity,
        wash_angle: value.wash_angle,
        background_image: value.background_image,
        background_opacity: value.background_opacity,
    }
}

/// Convert engine overlay settings to the engine-free snapshot.
pub fn overlay_from_engine(value: &engine_overlay::OverlaySettings) -> OverlaySettings {
    let plate = &value.identity_plate;
    let stars = &value.rating_stars;
    let wm = &value.watermark;
    OverlaySettings {
        identity_plate: IdentityPlate {
            enabled: plate.enabled,
            text: plate.text.clone(),
            image: plate.image.clone(),
            size: plate.size,
            color: plate.color,
            opacity: plate.opacity,
            place: placement(&plate.place),
            behind: plate.behind,
        },
        rating_stars: RatingStars { enabled: stars.enabled, color: stars.color, size: stars.size, place: placement(&stars.place) },
        texts: value
            .texts
            .iter()
            .map(|text| TextOverlay {
                text: text.text.clone(),
                size: text.size,
                color: text.color,
                opacity: text.opacity,
                place: placement(&text.place),
                shadow: TextShadow {
                    on: text.shadow.on,
                    opacity: text.shadow.opacity,
                    offset: text.shadow.offset,
                    radius: text.shadow.radius,
                    angle: text.shadow.angle,
                },
            })
            .collect(),
        show_watermark: value.show_watermark,
        watermark: Watermark {
            text: wm.text.clone(),
            photo_tags: wm.photo_tags,
            vertical: wm.vertical,
            size: wm.size,
            opacity: wm.opacity,
            anchor: anchor(wm.anchor),
            inset_x: wm.inset_x,
            inset_y: wm.inset_y,
            rotation: wm.rotation,
            color: wm.color,
            shadow: wm.shadow,
            image: wm.image.clone(),
            image_width: wm.image_width,
        },
    }
}

fn title_content(content: engine_title::TitleContent) -> TitleContent {
    match content {
        engine_title::TitleContent::None => TitleContent::None,
        engine_title::TitleContent::IdentityPlate => TitleContent::IdentityPlate,
        engine_title::TitleContent::Text => TitleContent::Text,
    }
}

/// Convert one engine title screen to the engine-free snapshot.
pub fn title_screen_from_engine(screen: &engine_title::TitleScreen) -> TitleScreen {
    TitleScreen {
        enabled: screen.enabled,
        color: screen.color,
        content: title_content(screen.content),
        text: screen.text.clone(),
        override_color: screen.override_color,
        text_color: screen.text_color,
        scale: screen.scale,
        duration: screen.duration,
    }
}

/// Convert engine title settings to the engine-free snapshot.
pub fn titles_from_engine(value: &engine_title::TitleSettings) -> TitleSettings {
    TitleSettings { intro: title_screen_from_engine(&value.intro), ending: title_screen_from_engine(&value.ending) }
}

/// The current slideshow look as engine-free data.
pub fn look_from_session(session: &Session) -> SlideshowLook {
    SlideshowLook {
        playback: playback_from_engine(&session.slideshow),
        layout: layout_from_engine(&session.slide_layout),
        overlays: overlay_from_engine(&session.slide_overlays),
        titles: titles_from_engine(&session.slide_titles),
    }
}

/// Convert a template's engine look into the API preview model.
pub fn template_preview(template: &lightcraft_engine::slide_template::Template, shown_name: String) -> TemplatePreview {
    TemplatePreview {
        name: shown_name,
        description: template.description.clone(),
        look: SlideshowLook {
            playback: playback_from_engine(&template.look.playback),
            layout: layout_from_engine(&template.look.layout),
            overlays: overlay_from_engine(&template.look.overlays),
            titles: titles_from_engine(&template.look.titles),
        },
    }
}

/// The overlay warnings reported by the engine.
pub fn overlay_warnings(session: &Session) -> Vec<String> {
    session.slide_overlays.warnings()
}

/// The title warnings reported by the engine.
pub fn title_warnings(session: &Session) -> Vec<String> {
    session.slide_titles.warnings(&session.slide_overlays)
}

fn is_current_look(look: &EngineSlideLook, now: &EngineSlideLook) -> bool {
    look.layout == now.layout && look.overlays == now.overlays && look.titles == now.titles && {
        let mut playback = look.playback.clone();
        playback.prepare_previews = now.playback.prepare_previews;
        playback == now.playback
    }
}

fn template_entry(template: &lightcraft_engine::slide_template::Template, current: bool) -> TemplateEntry {
    TemplateEntry {
        id: template.id.clone(),
        name: template.name.clone(),
        description: template.description.clone(),
        builtin: template.builtin,
        current,
    }
}

/// The Template Browser listing and previous settings for the open session.
pub fn template_listing(session: &mut Session) -> TemplateListing {
    let now = EngineSlideLook::of(session);
    let listing = session.slide_templates();
    let templates = listing.templates.iter().map(|template| template_entry(template, is_current_look(&template.look, &now))).collect();
    let previous = session.slide_template(lightcraft_engine::slide_template::PREVIOUS).ok().map(|template| template_entry(&template, false));
    TemplateListing {
        templates,
        previous,
        problems: listing.problems.clone(),
        has_dir: session.slide_templates_dir.is_some(),
        can_import: false,
        can_export: false,
    }
}

fn finite(name: &str, value: f64) -> Result<f64, String> {
    if value.is_finite() { Ok(value) } else { Err(format!("`{name}` must be a finite number")) }
}

fn fade_color_json(color: Option<[u8; 3]>) -> Value {
    match color {
        None => Value::Null,
        Some([0, 0, 0]) => json!("#000000"),
        Some([255, 255, 255]) => json!("#ffffff"),
        Some(color) => json!(color),
    }
}

fn validate_playback_action(action: &PlaybackAction) -> Result<(), String> {
    match action {
        PlaybackAction::Slider { key, step: ValueStep::Save(v) | ValueStep::Preview(v) } => match key {
            PlaybackKey::SlideDuration | PlaybackKey::FadeDuration => finite(key.key(), *v).map(|_| ()),
            PlaybackKey::PanAndZoomAmount => {
                let v = finite("panAndZoomAmount", *v)?;
                if (0.0..=1.0).contains(&v) { Ok(()) } else { Err("`panAndZoomAmount` must be from 0 (low) to 1 (high)".into()) }
            }
        },
        _ => Ok(()),
    }
}

/// Adapt a non-slider playback action to a registered command.
pub fn playback_command(settings: &PlaybackSettings, action: &PlaybackAction) -> Result<Option<Command>, String> {
    validate_playback_action(action)?;
    Ok(match action {
        PlaybackAction::SetManual(on) => Some(("slideshow.playback", json!({"manual": on}))),
        PlaybackAction::SetFadeColor(color) => Some(("slideshow.playback", json!({"fadeColor": fade_color_json(*color)}))),
        PlaybackAction::SetPanAndZoom(on) => Some(("slideshow.playback", json!({"panAndZoom": on}))),
        PlaybackAction::SetRandomOrder(on) => Some(("slideshow.playback", json!({"randomOrder": on}))),
        PlaybackAction::SetRepeat(on) => Some(("slideshow.playback", json!({"repeat": on}))),
        PlaybackAction::SetPreparePreviews(on) => Some(("slideshow.playback", json!({"preparePreviews": on}))),
        PlaybackAction::Slider { step: ValueStep::Save(v), .. } => {
            let key = match action {
                PlaybackAction::Slider { key, .. } => key.key(),
                _ => return Ok(None),
            };
            let _ = settings;
            Some(("slideshow.playback", json!({ key: v })))
        }
        PlaybackAction::Slider { .. } => None,
    })
}

/// Apply one playback slider step to the session. Returns the command the host must run through
/// `app.run`, if any. The duration gesture remembers the full starting settings so a preview can
/// clamp the fade without losing it on release or Escape.
pub fn apply_playback_step(
    session: &mut Session,
    key: PlaybackKey,
    step: ValueStep,
    start: &mut Option<PlaybackSettings>,
) -> Result<Option<Command>, String> {
    validate_playback_action(&PlaybackAction::Slider { key, step })?;
    match step {
        ValueStep::Begin(_) => {
            *start = Some(playback_from_engine(&session.slideshow));
            Ok(None)
        }
        ValueStep::Preview(value) => {
            if key == PlaybackKey::PanAndZoomAmount {
                let next = session.slideshow.merged(&json!({ key.key(): value }))?;
                session.slideshow = next;
                return Ok(None);
            }
            let from = start.clone().unwrap_or_else(|| {
                let current = playback_from_engine(&session.slideshow);
                *start = Some(current.clone());
                current
            });
            let next = playback_to_engine(&from).merged(&json!({ key.key(): value }))?;
            session.slideshow = next;
            Ok(None)
        }
        ValueStep::Save(value) => {
            if key == PlaybackKey::PanAndZoomAmount {
                return Ok(Some(("slideshow.playback", json!({ key.key(): value }))));
            }
            let from = start.clone().unwrap_or_else(|| playback_from_engine(&session.slideshow));
            session.slideshow = playback_to_engine(&from);
            Ok(Some(("slideshow.playback", json!({ key.key(): value }))))
        }
        ValueStep::End => {
            *start = None;
            Ok(None)
        }
    }
}

/// Whether committing this slider step needs the host to call `session.save_prefs()` after the
/// command, because the live preview already holds the value the command sees.
pub fn playback_step_needs_save(key: PlaybackKey, step: ValueStep) -> bool {
    key == PlaybackKey::PanAndZoomAmount && matches!(step, ValueStep::Save(_))
}

fn layout_value(action: &LayoutAction) -> Result<Option<Value>, String> {
    Ok(match action {
        LayoutAction::SetLinkMargins(on) => Some(json!({"linkMargins": on})),
        LayoutAction::SetShowGuides(on) => Some(json!({"showGuides": on})),
        LayoutAction::SetAspect(aspect) => Some(json!({"aspect": aspect.id()})),
        LayoutAction::SetZoomToFill(on) => Some(json!({"zoomToFill": on})),
        LayoutAction::SetStrokeBorder(on) => Some(json!({"strokeBorder": on})),
        LayoutAction::SetStrokeColor(color) => Some(json!({"strokeColor": color})),
        LayoutAction::SetStrokeWidth(v) => Some(json!({"strokeWidth": finite("strokeWidth", *v)?})),
        LayoutAction::SetCastShadow(on) => Some(json!({"castShadow": on})),
        LayoutAction::SetShadowOpacity(v) => Some(json!({"shadowOpacity": finite("shadowOpacity", *v)?})),
        LayoutAction::SetShadowOffset(v) => Some(json!({"shadowOffset": finite("shadowOffset", *v)?})),
        LayoutAction::SetShadowRadius(v) => Some(json!({"shadowRadius": finite("shadowRadius", *v)?})),
        LayoutAction::SetShadowAngle(v) => Some(json!({"shadowAngle": finite("shadowAngle", *v)?})),
        LayoutAction::SetBackdropColor(color) => Some(json!({"backdropColor": color})),
        LayoutAction::SetColorWash(on) => Some(json!({"colorWash": on})),
        LayoutAction::SetWashColor(color) => Some(json!({"washColor": color})),
        LayoutAction::SetWashOpacity(v) => Some(json!({"washOpacity": finite("washOpacity", *v)?})),
        LayoutAction::SetWashAngle(v) => Some(json!({"washAngle": finite("washAngle", *v)?})),
        LayoutAction::SetBackgroundImage(id) => Some(json!({"backgroundImage": id})),
        LayoutAction::SetBackgroundOpacity(v) => Some(json!({"backgroundOpacity": finite("backgroundOpacity", *v)?})),
        LayoutAction::Set(key, value) => Some(json!({ key.key(): finite(key.key(), *value)? })),
        LayoutAction::Preview(_, value) => {
            finite("layout preview", *value)?;
            None
        }
        LayoutAction::Reset => None,
    })
}

/// Adapt a slide layout action to a registered command.
pub fn layout_command(settings: &SlideSettings, action: &LayoutAction) -> Result<Option<Command>, String> {
    let _ = settings;
    if matches!(action, LayoutAction::Reset) {
        return Ok(Some(("slideshow.layout", EngineSlideSettings::default().to_json())));
    }
    Ok(layout_value(action)?.map(|value| ("slideshow.layout", value)))
}

/// Merge a slider preview into the session's layout in memory (no command, no save).
pub fn apply_layout_preview(session: &mut Session, key: LayoutSliderKey, value: f64) -> Result<bool, String> {
    let value = finite(key.key(), value)?;
    let next = session.slide_layout.merged(&json!({ key.key(): value }))?;
    if next == session.slide_layout {
        return Ok(false);
    }
    session.slide_layout = next;
    Ok(true)
}

fn placement_key<'a>(
    field: &'a str,
    anchor: Option<Anchor>,
    relative: Option<RelativeTo>,
    offset: Option<(&'a str, f64)>,
) -> Result<(&'a str, Value), String> {
    if let Some(anchor) = anchor {
        return Ok((field, json!(anchor.id())));
    }
    if let Some(relative) = relative {
        return Ok((field, json!(relative.id())));
    }
    if let Some((key, value)) = offset {
        return Ok((key, json!(finite(key, value)?)));
    }
    Err("overlay placement change is missing a field".into())
}

fn overlay_patch(edit: &OverlayEdit, texts_len: Option<usize>) -> Result<Value, String> {
    Ok(match edit {
        OverlayEdit::Plate(field) => {
            let (key, value) = match field {
                PlateField::Enabled(on) => ("enabled", json!(on)),
                PlateField::Text(text) => ("text", json!(text)),
                PlateField::Image(image) => ("image", json!(image)),
                PlateField::Size(v) => ("size", json!(finite("size", *v)?)),
                PlateField::Color(color) => ("color", json!(color)),
                PlateField::Opacity(v) => ("opacity", json!(finite("opacity", *v)?)),
                PlateField::Anchor(a) => placement_key("anchor", Some(*a), None, None)?,
                PlateField::RelativeTo(r) => placement_key("relativeTo", None, Some(*r), None)?,
                PlateField::OffsetX(v) => placement_key("offsetX", None, None, Some(("offsetX", *v)))?,
                PlateField::OffsetY(v) => placement_key("offsetY", None, None, Some(("offsetY", *v)))?,
                PlateField::Behind(on) => ("behind", json!(on)),
            };
            json!({"identityPlate": {key: value}})
        }
        OverlayEdit::Stars(field) => {
            let (key, value) = match field {
                StarsField::Enabled(on) => ("enabled", json!(on)),
                StarsField::Color(color) => ("color", json!(color)),
                StarsField::Size(v) => ("size", json!(finite("size", *v)?)),
                StarsField::Anchor(a) => placement_key("anchor", Some(*a), None, None)?,
                StarsField::RelativeTo(r) => placement_key("relativeTo", None, Some(*r), None)?,
                StarsField::OffsetX(v) => placement_key("offsetX", None, None, Some(("offsetX", *v)))?,
                StarsField::OffsetY(v) => placement_key("offsetY", None, None, Some(("offsetY", *v)))?,
            };
            json!({"ratingStars": {key: value}})
        }
        OverlayEdit::Text { index, total, change } => {
            if *total > MAX_TEXTS || *index >= *total {
                return Err(format!("text overlay {index} is outside the {total} overlay rows"));
            }
            let (key, value) = match change {
                TextChange::Text(text) => ("text", json!(text)),
                TextChange::Size(v) => ("size", json!(finite("size", *v)?)),
                TextChange::Color(color) => ("color", json!(color)),
                TextChange::Opacity(v) => ("opacity", json!(finite("opacity", *v)?)),
                TextChange::Anchor(a) => ("anchor", json!(a.id())),
                TextChange::RelativeTo(r) => ("relativeTo", json!(r.id())),
                TextChange::OffsetX(v) => ("offsetX", json!(finite("offsetX", *v)?)),
                TextChange::OffsetY(v) => ("offsetY", json!(finite("offsetY", *v)?)),
                TextChange::Shadow(on) => ("shadow", json!(on)),
                TextChange::ShadowOpacity(v) => ("shadowOpacity", json!(finite("shadowOpacity", *v)?)),
                TextChange::ShadowOffset(v) => ("shadowOffset", json!(finite("shadowOffset", *v)?)),
                TextChange::ShadowRadius(v) => ("shadowRadius", json!(finite("shadowRadius", *v)?)),
                TextChange::ShadowAngle(v) => ("shadowAngle", json!(finite("shadowAngle", *v)?)),
            };
            let list: Vec<Value> = (0..*total).map(|row| if row == *index { json!({key: value}) } else { json!({}) }).collect();
            json!({"texts": list})
        }
        OverlayEdit::AddText => {
            if texts_len.is_some_and(|len| len >= MAX_TEXTS) {
                return Err(format!("at most {MAX_TEXTS} text overlays"));
            }
            json!({"addText": {}})
        }
        OverlayEdit::RemoveText(index) => {
            if texts_len.is_some_and(|len| *index >= len) {
                return Err(format!("no text overlay {index}"));
            }
            json!({"removeText": index})
        }
        OverlayEdit::ShowWatermark(on) => json!({"showWatermark": on}),
        OverlayEdit::Watermark(field) => {
            let (key, value) = match field {
                WatermarkField::Text(text) => ("text", json!(text)),
                WatermarkField::Size(v) => ("size", json!(finite("size", *v)?)),
                WatermarkField::Opacity(v) => ("opacity", json!(finite("opacity", *v)?)),
                WatermarkField::Anchor(a) => ("anchor", json!(a.id())),
            };
            json!({"watermark": {key: value}})
        }
    })
}

/// Adapt an overlay action to a registered command.
pub fn overlay_command(settings: &OverlaySettings, action: &OverlayAction) -> Result<Option<Command>, String> {
    match action {
        OverlayAction::Commit(edit) => Ok(Some(("slideshow.overlays", overlay_patch(edit, Some(settings.texts.len()))?))),
        OverlayAction::Preview(_) | OverlayAction::ChoosePlateImage | OverlayAction::UseExportWatermark => Ok(None),
    }
}

/// Merge a slider preview into the session's overlays in memory (no command, no save).
pub fn apply_overlay_preview(session: &mut Session, edit: &OverlayEdit) -> Result<bool, String> {
    let patch = overlay_patch(edit, Some(session.slide_overlays.texts.len()))?;
    let next = session.slide_overlays.merged(&patch)?;
    if next == session.slide_overlays {
        return Ok(false);
    }
    session.slide_overlays = next;
    Ok(true)
}

/// The command applying a raw export watermark copied from the last export.
pub fn export_watermark_command(watermark: &Value) -> Command {
    ("slideshow.overlays", json!({"watermark": watermark}))
}

fn title_patch(action: &TitleAction) -> Result<Option<Value>, String> {
    Ok(match action {
        TitleAction::SetEnabled(title, on) => Some(json!({ title.id(): {"enabled": on} })),
        TitleAction::SetColor(title, color) => Some(json!({ title.id(): {"color": color} })),
        TitleAction::SetContent(title, content) => Some(json!({ title.id(): {"content": content.id()} })),
        TitleAction::SetText(title, text) => Some(json!({ title.id(): {"text": text} })),
        TitleAction::SetScale { title, value, .. } => Some(json!({ title.id(): {"scale": finite("scale", *value)?} })),
        TitleAction::SetOverrideColor(title, on) => Some(json!({ title.id(): {"overrideColor": on} })),
        TitleAction::SetTextColor(title, color) => Some(json!({ title.id(): {"textColor": color} })),
        TitleAction::SetOwnDuration { title, own, slide_duration } => {
            let duration = if *own { json!(finite("duration", *slide_duration)?) } else { Value::Null };
            Some(json!({ title.id(): {"duration": duration} }))
        }
        TitleAction::SetDuration { title, value, .. } => Some(json!({ title.id(): {"duration": finite("duration", *value)?} })),
    })
}

/// Adapt a title screen action to a registered command.
pub fn titles_command(action: &TitleAction) -> Result<Option<Command>, String> {
    if matches!(action, TitleAction::SetScale { preview: true, .. } | TitleAction::SetDuration { preview: true, .. }) {
        return Ok(None);
    }
    Ok(title_patch(action)?.map(|patch| ("slideshow.titles", patch)))
}

/// Merge a slider preview into the session's title screens in memory (no command, no save).
pub fn apply_titles_preview(session: &mut Session, action: &TitleAction) -> Result<bool, String> {
    if !matches!(action, TitleAction::SetScale { preview: true, .. } | TitleAction::SetDuration { preview: true, .. }) {
        return Ok(false);
    }
    let Some(patch) = title_patch(action)? else { return Ok(false) };
    let next = session.slide_titles.merged(&patch)?;
    if next == session.slide_titles {
        return Ok(false);
    }
    session.slide_titles = next;
    Ok(true)
}

/// Adapt a Template Browser action to a registered command when it has one.
pub fn template_command(action: &TemplateAction) -> Result<Option<Command>, String> {
    Ok(match action {
        TemplateAction::Apply(id) | TemplateAction::Update(id) | TemplateAction::Delete(id) | TemplateAction::Export(id) => {
            if id.trim().is_empty() {
                return Err("a template action needs a template id".into());
            }
            match action {
                TemplateAction::Apply(_) => Some(("slideshow.templates.apply", json!({"id": id}))),
                TemplateAction::Update(_) => Some(("slideshow.templates.update", json!({"id": id}))),
                TemplateAction::Delete(_) => Some(("slideshow.templates.delete", json!({"id": id}))),
                _ => None,
            }
        }
        TemplateAction::Rename { id, name } => {
            if id.trim().is_empty() {
                return Err("a template action needs a template id".into());
            }
            lightcraft_engine::slide_template::valid_name(name)?;
            Some(("slideshow.templates.rename", json!({"id": id, "name": name})))
        }
        TemplateAction::Save(name) => {
            let name = lightcraft_engine::slide_template::valid_name(name)?;
            Some(("slideshow.templates.save", json!({"name": name})))
        }
        TemplateAction::Import => None,
    })
}

/// The command exporting template `id` to a host-chosen path.
pub fn template_export_command(id: &str, path: &str) -> Command {
    ("slideshow.templates.export", json!({"id": id, "path": path}))
}

/// The command importing one host-chosen template file.
pub fn template_import_command(path: &str) -> Command {
    ("slideshow.templates.import", json!({"path": path}))
}

/// The command opening an export dialog for `format`.
pub fn export_command(format: SlideshowExportFormat) -> Command {
    ("dialog.slideshowExport", json!({"format": format.id()}))
}

/// The title screen named by API state.
pub fn title_from_api(title: SlideTitle) -> lightcraft_engine::slideshow::Title {
    match title {
        SlideTitle::Intro => lightcraft_engine::slideshow::Title::Intro,
        SlideTitle::Ending => lightcraft_engine::slideshow::Title::Ending,
    }
}

/// The API title screen for an engine value.
pub fn title_to_api(title: lightcraft_engine::slideshow::Title) -> SlideTitle {
    match title {
        lightcraft_engine::slideshow::Title::Intro => SlideTitle::Intro,
        lightcraft_engine::slideshow::Title::Ending => SlideTitle::Ending,
    }
}
