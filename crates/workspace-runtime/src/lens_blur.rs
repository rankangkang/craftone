//! Lens Blur snapshots and registered-command adaptation.
use std::sync::Arc;

use lightcraft_engine::{
    Session,
    catalog::PhotoId,
    develop::{DevelopSettings, FocusShape as EngineShape, LensBlur as EngineLensBlur},
    pipeline::lens_blur::awaiting_ai,
};
use lightcraft_workspace_api::{
    PhotoRef,
    edit::{Parameter, Ramp, Scalar},
    lens_blur::{Action, Brush, BrushField, FocusMask, FocusShape, LensBlur, Tool, Waiting},
};
use serde_json::{Value, json};

pub type Command = (&'static str, Value);

/// Host-owned shared brush preferences passed into the runtime snapshot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BrushState {
    pub amount: f32,
    pub size: f32,
    pub feather: f32,
    pub flow: f32,
    pub auto_mask: bool,
}

struct Snapshot {
    stamp: lightcraft_workspace_api::saved::Stamp,
    settings: Arc<DevelopSettings>,
    brush: BrushState,
    tool: Option<Tool>,
    view: Arc<LensBlur>,
}

/// Bounded snapshot cache for one Lens Blur section.
#[derive(Default)]
pub struct Cache {
    snapshot: Option<Snapshot>,
}

impl Cache {
    pub fn read(&mut self, s: &Session, photo: PhotoRef, brush: BrushState, tool: Option<Tool>) -> Option<Arc<LensBlur>> {
        let id = crate::photos::resolve(s, photo).ok()?;
        let settings = s.develop_of(id)?;
        let stamp = crate::saved::stamp(s, id);
        if let Some(old) = &self.snapshot
            && old.stamp == stamp
            && old.brush == brush
            && old.tool == tool
            && Arc::ptr_eq(&old.settings, &settings)
        {
            return Some(old.view.clone());
        }
        let view = Arc::new(build(s, photo, &settings, brush, tool)?);
        self.snapshot = Some(Snapshot { stamp, settings, brush, tool, view: view.clone() });
        Some(view)
    }
}

/// Uncached read for adapters and tests that already hold the live session settings.
pub fn read(s: &Session, photo: PhotoRef, brush: BrushState, tool: Option<Tool>) -> Option<LensBlur> {
    let id = crate::photos::resolve(s, photo).ok()?;
    let settings = s.develop_of(id)?;
    build(s, photo, &settings, brush, tool)
}

fn build(s: &Session, photo: PhotoRef, settings: &DevelopSettings, brush: BrushState, tool: Option<Tool>) -> Option<LensBlur> {
    let b: &EngineLensBlur = &settings.lens_blur;
    let amount = crate::edit::scalar(settings, "lensBlur.amount", b.enabled)?;
    let boost = crate::edit::scalar(settings, "lensBlur.boost", b.enabled)?;
    let transition = crate::edit::scalar(settings, "lensBlur.transition", b.enabled)?;
    let masks = settings.masks.iter().map(|mask| FocusMask { id: mask.id, name: mask.name.clone() }).collect::<Vec<_>>();
    let chosen = b.focus_mask.and_then(|id| settings.masks.iter().find(|mask| mask.id == id));
    let waiting = match chosen {
        Some(mask) if awaiting_ai(mask) => {
            if s.segmenter.busy() {
                Waiting::Finding
            } else {
                Waiting::NotSelected
            }
        }
        _ => Waiting::None,
    };
    let brush = Brush {
        amount: ui_scalar("ui.lensBlurBrushAmount", "Amount", f64::from(brush.amount), 1.0, 100.0, 100.0, b.enabled),
        size: ui_scalar("ui.brushSize", "Size", (brush.size * 400.0) as f64, 1.0, 100.0, 1.0, b.enabled),
        feather: ui_scalar("ui.brushFeather", "Feather", f64::from(brush.feather), 0.0, 100.0, 0.0, b.enabled),
        flow: ui_scalar("ui.brushFlow", "Flow", f64::from(brush.flow), 1.0, 100.0, 1.0, b.enabled),
        auto_mask: brush.auto_mask,
    };
    Some(LensBlur {
        photo,
        enabled: b.enabled,
        amount,
        boost,
        transition,
        focus_mask: b.focus_mask,
        has_mask: chosen.is_some(),
        masks,
        shape: shape_of(b.shape),
        centered: b.area.is_none(),
        waiting,
        painted: !b.focus_strokes.is_empty() || !b.blur_strokes.is_empty(),
        brush,
        tool,
    })
}

fn ui_scalar(id: &'static str, label: &'static str, value: f64, min: f64, max: f64, default: f64, enabled: bool) -> Scalar {
    let span = (max - min).max(1e-12);
    Scalar {
        parameter: Parameter { id, value, default, min, max, step: 1.0, position: ((value - min) / span).clamp(0.0, 1.0), enabled },
        label,
        id: None,
        spoken: None,
        shown: format!("{value:.0}"),
        ramp: Ramp::Plain,
    }
}

pub fn shape_of(shape: EngineShape) -> FocusShape {
    match shape {
        EngineShape::Round => FocusShape::Round,
        EngineShape::Wide => FocusShape::Wide,
        EngineShape::Tall => FocusShape::Tall,
        EngineShape::Auto => FocusShape::Auto,
    }
}

fn engine_shape(shape: FocusShape) -> EngineShape {
    match shape {
        FocusShape::Round => EngineShape::Round,
        FocusShape::Wide => EngineShape::Wide,
        FocusShape::Tall => EngineShape::Tall,
        FocusShape::Auto => EngineShape::Auto,
    }
}

fn active_photo(s: &Session, photo: PhotoRef) -> Result<PhotoId, String> {
    let id = crate::photos::resolve(s, photo)?;
    if s.active() != Some(id) {
        return Err("The editing target has changed".into());
    }
    Ok(id)
}

/// Map one Lens Blur action to the existing registered command, or report a no-op / host action.
pub fn command(s: &Session, action: &Action) -> Result<Option<Command>, String> {
    match action {
        Action::SetEnabled { photo, enabled } => {
            let id = active_photo(s, *photo)?;
            let settings = s.develop_of(id).ok_or("The editing target has changed")?;
            let b = &settings.lens_blur;
            if b.enabled == *enabled {
                return Ok(None);
            }
            let mut patch = json!({"enabled": enabled});
            if *enabled && b.amount == 0.0 {
                patch["amount"] = json!(50.0);
            }
            Ok(Some(("develop.merge", json!({"settings":{"lens_blur":patch},"label":"Lens Blur"}))))
        }
        Action::SetShape { photo, shape } => {
            let id = active_photo(s, *photo)?;
            let settings = s.develop_of(id).ok_or("The editing target has changed")?;
            let b = &settings.lens_blur;
            if b.shape == engine_shape(*shape) && b.area.is_none() {
                return Ok(None);
            }
            Ok(Some(("develop.merge", json!({"settings":{"lens_blur":{"shape":shape.key(),"area":null}},"label":"Lens Blur Shape"}))))
        }
        Action::SelectFocus { photo, mask } => {
            let id = active_photo(s, *photo)?;
            let settings = s.develop_of(id).ok_or("The editing target has changed")?;
            if let Some(mask) = mask
                && !settings.masks.iter().any(|candidate| candidate.id == *mask)
            {
                return Err("The editing target has changed".into());
            }
            let b = &settings.lens_blur;
            if mask.is_some() && b.focus_mask == *mask {
                return Ok(None);
            }
            if mask.is_none() && b.focus_mask.is_none() && b.shape == EngineShape::Auto {
                return Ok(None);
            }
            let mut patch = json!({"focus_mask": mask});
            if mask.is_none() {
                patch["shape"] = json!("auto");
            }
            Ok(Some(("develop.merge", json!({"settings":{"lens_blur":patch},"label":"Lens Blur Focus"}))))
        }
        Action::FindSubject { photo } => {
            active_photo(s, *photo)?;
            Ok(Some(("lensBlur.findSubject", json!({}))))
        }
        Action::ResetBrush { photo } => {
            let id = active_photo(s, *photo)?;
            let settings = s.develop_of(id).ok_or("The editing target has changed")?;
            let b = &settings.lens_blur;
            if b.focus_strokes.is_empty() && b.blur_strokes.is_empty() {
                return Ok(None);
            }
            Ok(Some(("lensBlur.brushReset", json!({}))))
        }
        Action::SetTool { .. } | Action::SetAutoMask { .. } | Action::SetBrush { .. } => Err("This lens blur request belongs to the host".into()),
    }
}

pub fn tool_name(tool: Tool) -> &'static str {
    match tool {
        Tool::Shape => "lensBlurShape",
        Tool::FocusBrush => "lensBlurFocus",
        Tool::BlurBrush => "lensBlurBlur",
    }
}

pub fn parse_tool(name: &str) -> Option<Tool> {
    match name {
        "lensBlurShape" => Some(Tool::Shape),
        "lensBlurFocus" => Some(Tool::FocusBrush),
        "lensBlurBlur" => Some(Tool::BlurBrush),
        _ => None,
    }
}

/// Controls whose translated labels the Lens Blur view needs.
pub const CONTROL_IDS: [&str; 3] = ["lensBlur.amount", "lensBlur.boost", "lensBlur.transition"];

pub fn brush_field_name(field: BrushField) -> &'static str {
    match field {
        BrushField::Amount => "ui.lensBlurBrushAmount",
        BrushField::Size => "ui.brushSize",
        BrushField::Feather => "ui.brushFeather",
        BrushField::Flow => "ui.brushFlow",
    }
}
