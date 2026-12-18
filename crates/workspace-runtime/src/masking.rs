//! Masking snapshots and registered-command adaptation.
use std::sync::Arc;

use lightcraft_engine::{
    Session,
    catalog::PhotoId,
    cmd::mask_effects,
    color::{REC2020, SRGB, perceptual::oklab_to_2020, transfer::linear_to_srgb},
    develop::{DevelopSettings, LocalAdjustments, Mask, MaskShape},
};
use lightcraft_workspace_api::{
    PhotoRef,
    masking::{
        AdjustmentAction, AdjustmentEdit, AdjustmentField, AdjustmentScalar, Adjustments, Brush, BrushAction, BrushField, BrushOwner, BrushState,
        Component, ComponentField, ComponentScalar, ComponentShape, EditEvent, EditTarget, Header, LensBlurBlock, LensBlurField, LocalField,
        MaskTitle, Overlay, OverlayAction, OverlayMode, OverlayState, RangeEdit, RangeEvent,
    },
};
use serde_json::{Value, json};

pub type Command = (&'static str, Value);

struct MaskSnapshot {
    photo: PhotoRef,
    mask: u32,
    revision: u64,
    settings: Arc<DevelopSettings>,
    view: Arc<Adjustments>,
}

struct EmptySnapshot {
    photo: PhotoRef,
    revision: u64,
    settings: Arc<DevelopSettings>,
    view: Arc<Adjustments>,
}

struct OverlaySnapshot {
    photo: PhotoRef,
    revision: u64,
    active: Option<PhotoId>,
    active_mask: Option<u32>,
    settings: Arc<DevelopSettings>,
    state: OverlayState,
    view: Arc<Overlay>,
}

struct BrushSnapshot {
    owner: BrushOwner,
    revision: u64,
    active: Option<PhotoId>,
    active_mask: Option<u32>,
    settings: Arc<DevelopSettings>,
    state: BrushState,
    view: Arc<Brush>,
}

/// Bounded single-snapshot caches for the active mask's controls, overlay strip and brush preferences.
#[derive(Default)]
pub struct Cache {
    mask: Option<MaskSnapshot>,
    empty: Option<EmptySnapshot>,
    overlay: Option<OverlaySnapshot>,
    brush: Option<BrushSnapshot>,
}

impl Cache {
    /// The selected mask's adjustments, reused while the photo, mask, revision and settings Arc hold.
    pub fn read(&mut self, s: &Session, photo: PhotoRef, mask: u32) -> Option<Arc<Adjustments>> {
        let id = crate::photos::resolve(s, photo).ok()?;
        let settings = s.develop_of(id)?;
        if !settings.masks.iter().any(|candidate| candidate.id == mask) {
            return None;
        }
        let revision = s.catalog.revision;
        if let Some(old) = &self.mask
            && old.photo == photo
            && old.mask == mask
            && old.revision == revision
            && Arc::ptr_eq(&old.settings, &settings)
        {
            return Some(old.view.clone());
        }
        let view = Arc::new(build(photo, mask, revision, &settings)?);
        self.mask = Some(MaskSnapshot { photo, mask, revision, settings, view: view.clone() });
        Some(view)
    }

    /// The disabled empty-preview model used while no mask is selected.
    pub fn read_empty(&mut self, s: &Session, photo: PhotoRef) -> Option<Arc<Adjustments>> {
        let id = crate::photos::resolve(s, photo).ok()?;
        let settings = s.develop_of(id)?;
        let revision = s.catalog.revision;
        if let Some(old) = &self.empty
            && old.photo == photo
            && old.revision == revision
            && Arc::ptr_eq(&old.settings, &settings)
        {
            return Some(old.view.clone());
        }
        let mut view = Adjustments::empty(photo);
        view.revision = revision;
        let view = Arc::new(view);
        self.empty = Some(EmptySnapshot { photo, revision, settings, view: view.clone() });
        Some(view)
    }

    /// The photo-scoped overlay preferences and the selected mask's effective overlay visibility.
    pub fn read_overlay(&mut self, s: &Session, photo: PhotoRef, state: OverlayState) -> Option<Arc<Overlay>> {
        let id = crate::photos::resolve(s, photo).ok()?;
        let settings = s.develop_of(id)?;
        let revision = s.catalog.revision;
        let active = s.active();
        let active_mask = active.filter(|active| *active == id).and(s.active_mask);
        if let Some(old) = &self.overlay
            && old.photo == photo
            && old.active == active
            && old.active_mask == active_mask
            && old.state == state
            && old.revision == revision
            && Arc::ptr_eq(&old.settings, &settings)
        {
            return Some(old.view.clone());
        }
        let mask = active_mask.and_then(|mid| settings.masks.iter().find(|candidate| candidate.id == mid));
        let active_shown = match mask {
            Some(mask) if active == Some(id) => !state.active_hidden && (state.shown || mask.adjust == LocalAdjustments::default()),
            _ => state.shown,
        };
        let view = Arc::new(Overlay {
            photo,
            revision,
            shown: state.shown,
            active_shown,
            mode: state.mode,
            color: state.color,
            opacity: state.opacity,
            pins: state.pins,
            overlay_all: state.overlay_all,
        });
        self.overlay = Some(OverlaySnapshot { photo, revision, active, active_mask, settings, state, view: view.clone() });
        Some(view)
    }

    /// The selected mask's brush preferences, displayed in the panel's long-edge-percent units.
    pub fn read_brush(&mut self, s: &Session, owner: BrushOwner, state: BrushState) -> Option<Arc<Brush>> {
        let id = crate::photos::resolve(s, owner.photo).ok()?;
        if s.active() != Some(id) || s.active_mask != Some(owner.mask) {
            return None;
        }
        let settings = s.develop_of(id)?;
        if !settings.masks.iter().any(|candidate| candidate.id == owner.mask) {
            return None;
        }
        let revision = s.catalog.revision;
        let active = s.active();
        let active_mask = s.active_mask;
        if let Some(old) = &self.brush
            && old.owner == owner
            && old.active == active
            && old.active_mask == active_mask
            && old.state == state
            && old.revision == revision
            && Arc::ptr_eq(&old.settings, &settings)
        {
            return Some(old.view.clone());
        }
        let view = Arc::new(Brush {
            owner,
            revision,
            size: f64::from(state.size * 400.0),
            feather: f64::from(state.feather),
            flow: f64::from(state.flow),
            density: f64::from(state.density),
            auto_mask: state.auto_mask,
            pressure: state.pressure,
            erase: state.erase,
            workspace: state.workspace,
        });
        self.brush = Some(BrushSnapshot { owner, revision, active, active_mask, settings, state, view: view.clone() });
        Some(view)
    }
}

/// Uncached readers for adapters and tests that already hold live session settings.
pub fn read(s: &Session, photo: PhotoRef, mask: u32) -> Option<Adjustments> {
    let id = crate::photos::resolve(s, photo).ok()?;
    let settings = s.develop_of(id)?;
    build(photo, mask, s.catalog.revision, &settings)
}

pub fn read_empty(s: &Session, photo: PhotoRef) -> Option<Adjustments> {
    crate::photos::resolve(s, photo).ok()?;
    let mut view = Adjustments::empty(photo);
    view.revision = s.catalog.revision;
    Some(view)
}

pub fn read_overlay(s: &Session, photo: PhotoRef, state: OverlayState) -> Option<Overlay> {
    let id = crate::photos::resolve(s, photo).ok()?;
    let settings = s.develop_of(id)?;
    let active = s.active();
    let active_mask = active.filter(|active| *active == id).and(s.active_mask);
    let mask = active_mask.and_then(|mid| settings.masks.iter().find(|candidate| candidate.id == mid));
    let active_shown = match mask {
        Some(mask) if active == Some(id) => !state.active_hidden && (state.shown || mask.adjust == LocalAdjustments::default()),
        _ => state.shown,
    };
    Some(Overlay {
        photo,
        revision: s.catalog.revision,
        shown: state.shown,
        active_shown,
        mode: state.mode,
        color: state.color,
        opacity: state.opacity,
        pins: state.pins,
        overlay_all: state.overlay_all,
    })
}

pub fn read_brush(s: &Session, owner: BrushOwner, state: BrushState) -> Option<Brush> {
    let id = crate::photos::resolve(s, owner.photo).ok()?;
    if s.active() != Some(id) || s.active_mask != Some(owner.mask) {
        return None;
    }
    let settings = s.develop_of(id)?;
    if !settings.masks.iter().any(|candidate| candidate.id == owner.mask) {
        return None;
    }
    Some(Brush {
        owner,
        revision: s.catalog.revision,
        size: f64::from(state.size * 400.0),
        feather: f64::from(state.feather),
        flow: f64::from(state.flow),
        density: f64::from(state.density),
        auto_mask: state.auto_mask,
        pressure: state.pressure,
        erase: state.erase,
        workspace: state.workspace,
    })
}

/// Header for a photo with no active mask.
pub fn empty_header(s: &Session, photo: PhotoRef) -> Option<Header> {
    crate::photos::resolve(s, photo).ok()?;
    Some(Header::empty(photo))
}

fn build(photo: PhotoRef, mask_id: u32, revision: u64, settings: &DevelopSettings) -> Option<Adjustments> {
    let mask = settings.masks.iter().find(|mask| mask.id == mask_id)?;
    let locals =
        LocalField::ALL.into_iter().map(|field| AdjustmentScalar::new(AdjustmentField::Local(field), local_value(&mask.adjust, field))).collect();
    let amount = AdjustmentScalar::new(AdjustmentField::Amount, mask.adjust.amount);
    let refine = AdjustmentScalar::new(AdjustmentField::Refine, mask.refine);
    let lens_blur = LensBlurBlock {
        enabled: !mask.adjust.lens_blur_off,
        outside: mask.adjust.lens_blur_outside,
        rows: LensBlurField::ALL
            .into_iter()
            .map(|field| {
                let value = match field {
                    LensBlurField::Amount => mask.adjust.lens_blur,
                    LensBlurField::Boost => mask.adjust.lens_blur_boost,
                    LensBlurField::Transition => mask.adjust.lens_blur_transition,
                };
                AdjustmentScalar::new(AdjustmentField::LensBlur(field), value)
            })
            .collect(),
    };
    let components = mask
        .components
        .iter()
        .enumerate()
        .map(|(index, component)| Component { index, invert: component.invert, shape: component_shape(&component.shape) })
        .collect();
    Some(Adjustments {
        header: Header { photo, mask: Some(MaskTitle { id: mask.id, name: mask.name.clone(), invert: mask.invert }) },
        revision,
        locals,
        amount,
        refine,
        lens_blur,
        components,
    })
}

fn local_value(adjust: &LocalAdjustments, field: LocalField) -> f64 {
    mask_effects::get(adjust, field.key())
}

fn component_shape(shape: &MaskShape) -> ComponentShape {
    match shape {
        MaskShape::LuminanceRange { lo, hi, lo_feather, hi_feather } => {
            ComponentShape::Luminance { lo: *lo, hi: *hi, lo_feather: *lo_feather, hi_feather: *hi_feather }
        }
        MaskShape::DepthRange { lo, hi, feather } => ComponentShape::Depth { lo: *lo, hi: *hi, feather: *feather, available: false },
        MaskShape::ColorRange { samples, refine } => ComponentShape::ColorRange {
            samples: samples.iter().map(|sample| sample_rgb(*sample)).collect(),
            sample_count: samples.len(),
            refine: *refine,
        },
        MaskShape::Object { bounds, edge, .. } => ComponentShape::Object { bounds: *bounds, edge: *edge },
        MaskShape::Prompt { edge, .. } => ComponentShape::Prompt { edge: *edge },
        MaskShape::Radial { feather, .. } => ComponentShape::Radial { feather: *feather },
        _ => ComponentShape::Other,
    }
}

fn sample_rgb(sample: [f64; 3]) -> [u8; 3] {
    let lin2020 = oklab_to_2020(sample.map(|v| v as f32));
    let lin = REC2020.to_space(&SRGB).apply_f32(lin2020);
    lin.map(|v| (linear_to_srgb(v.clamp(0.0, 1.0)).clamp(0.0, 1.0) * 255.0).round() as u8)
}

fn active_photo(s: &Session, photo: PhotoRef) -> Result<PhotoId, String> {
    let id = crate::photos::resolve(s, photo)?;
    if s.active() != Some(id) {
        return Err("The editing target has changed".into());
    }
    Ok(id)
}

fn active_mask(s: &Session, photo: PhotoRef, mask: u32) -> Result<(PhotoId, Arc<DevelopSettings>, Mask), String> {
    let id = active_photo(s, photo)?;
    if s.active_mask != Some(mask) {
        return Err("The editing target has changed".into());
    }
    let settings = s.develop_of(id).ok_or("The editing target has changed")?;
    let found = settings.masks.iter().find(|candidate| candidate.id == mask).cloned().ok_or("The editing target has changed")?;
    Ok((id, settings, found))
}

fn component_exists(mask: &Mask, component: usize) -> Result<(), String> {
    if component < mask.components.len() { Ok(()) } else { Err("The editing target has changed".into()) }
}

/// The live engine interaction serial when it belongs to `photo` and matches `requested`.
/// A missing request never borrows whatever interaction happens to be live.
fn owned_serial(s: &Session, photo: PhotoId, requested: Option<u64>) -> Option<u64> {
    let serial = requested?;
    (s.interaction_serial() == Some(serial) && s.interaction.as_ref().is_some_and(|interaction| interaction.photo == photo)).then_some(serial)
}

fn finish_command(s: &Session, photo: PhotoRef, interaction: Option<u64>, cancel: bool) -> Result<Option<Command>, String> {
    let id = crate::photos::resolve(s, photo)?;
    let Some(serial) = interaction else {
        return Ok(None);
    };
    if s.interaction_serial() != Some(serial) || s.interaction.as_ref().is_none_or(|i| i.photo != id) {
        return Ok(None);
    };
    let command = if cancel { "develop.cancelInteraction" } else { "develop.endInteraction" };
    let params = json!({"interaction": serial});
    Ok(Some((command, params)))
}

fn with_interaction(mut command: Command, serial: Option<u64>) -> Command {
    if let Some(serial) = serial
        && let Some(object) = command.1.as_object_mut()
    {
        object.insert("interaction".into(), json!(serial));
    }
    command
}

fn value_command(mask: u32, field: AdjustmentField, value: f64, serial: Option<u64>) -> Command {
    let command = match field {
        AdjustmentField::Refine => ("mask.refine", json!({"id": mask, "value": value})),
        _ => ("mask.adjust", json!({"id": mask, "values": {field.key(): value}})),
    };
    with_interaction(command, serial)
}

fn current_field_value(mask: &Mask, field: AdjustmentField) -> f64 {
    match field {
        AdjustmentField::Local(field) => local_value(&mask.adjust, field),
        AdjustmentField::Amount => mask.adjust.amount,
        AdjustmentField::Refine => mask.refine,
        AdjustmentField::LensBlur(field) => match field {
            LensBlurField::Amount => mask.adjust.lens_blur,
            LensBlurField::Boost => mask.adjust.lens_blur_boost,
            LensBlurField::Transition => mask.adjust.lens_blur_transition,
        },
    }
}

fn set_component_value(mask: &mut Mask, component: usize, field: ComponentField, value: f64) -> Result<MaskShape, String> {
    let item = mask.components.get_mut(component).ok_or("The editing target has changed")?;
    match (field, &mut item.shape) {
        (ComponentField::Low, MaskShape::LuminanceRange { lo, hi, .. }) => {
            if !value.is_finite() || value >= *hi {
                return Err("Choose a non-empty luminance range".into());
            }
            *lo = value.clamp(0.0, 1.0);
        }
        (ComponentField::High, MaskShape::LuminanceRange { lo, hi, .. }) => {
            if !value.is_finite() || value <= *lo {
                return Err("Choose a non-empty luminance range".into());
            }
            *hi = value.clamp(0.0, 1.0);
        }
        (ComponentField::LowFeather, MaskShape::LuminanceRange { lo_feather, .. }) => {
            *lo_feather = value.clamp(0.0, 1.0);
        }
        (ComponentField::HighFeather, MaskShape::LuminanceRange { hi_feather, .. }) => {
            *hi_feather = value.clamp(0.0, 1.0);
        }
        (ComponentField::Smoothness, MaskShape::LuminanceRange { lo_feather, hi_feather, .. }) => {
            let f = (value.clamp(0.0, 100.0) / 100.0 * 0.5).clamp(0.0, 0.5);
            *lo_feather = f;
            *hi_feather = f;
        }
        (ComponentField::Low, MaskShape::DepthRange { lo, hi, .. }) => {
            if !value.is_finite() || value >= *hi {
                return Err("Choose a non-empty depth range".into());
            }
            *lo = value.clamp(0.0, 1.0);
        }
        (ComponentField::High, MaskShape::DepthRange { lo, hi, .. }) => {
            if !value.is_finite() || value <= *lo {
                return Err("Choose a non-empty depth range".into());
            }
            *hi = value.clamp(0.0, 1.0);
        }
        (ComponentField::Feather, MaskShape::DepthRange { feather, .. }) => {
            *feather = value.clamp(0.0, 1.0);
        }
        (ComponentField::Refine, MaskShape::ColorRange { refine, .. }) => *refine = value.clamp(0.0, 100.0),
        (ComponentField::Edge, MaskShape::Object { edge, .. } | MaskShape::Prompt { edge, .. }) => *edge = value.clamp(-100.0, 100.0),
        (ComponentField::Smoothness, MaskShape::DepthRange { feather, .. }) => *feather = (value.clamp(0.0, 100.0) / 100.0 * 0.5).clamp(0.0, 0.5),
        _ => return Err("The editing target has changed".into()),
    }
    Ok(item.shape.clone())
}

/// Map one typed Masking action to its registered command, or report a host-owned no-op.
pub fn command(s: &Session, action: &AdjustmentAction) -> Result<Option<Command>, String> {
    match action {
        AdjustmentAction::Edit(edit) => edit_command(s, edit),
        AdjustmentAction::Range(edit) => range_command(s, edit),
        AdjustmentAction::SetColorPicking { photo, mask, component, .. } => {
            let (_, _, current) = active_mask(s, *photo, *mask)?;
            component_exists(&current, *component)?;
            Ok(None)
        }
        AdjustmentAction::SetLuminanceMap { photo, .. } | AdjustmentAction::SetDepthMap { photo, .. } => {
            active_photo(s, *photo)?;
            Ok(None)
        }
        AdjustmentAction::ToggleLensBlurFolded { photo, mask } => {
            active_mask(s, *photo, *mask)?;
            Ok(None)
        }
        AdjustmentAction::SetLensBlurEnabled { photo, mask, on } => {
            let (_, _, current) = active_mask(s, *photo, *mask)?;
            if *on == !current.adjust.lens_blur_off {
                return Ok(None);
            }
            let mut values = json!({"lens_blur_off": !*on});
            if *on && current.adjust.lens_blur <= 0.0 {
                values["lens_blur"] = json!(50.0);
            }
            Ok(Some(("mask.adjust", json!({"id": mask, "values": values}))))
        }
        AdjustmentAction::SetLensBlurOutside { photo, mask, outside } => {
            let (_, _, current) = active_mask(s, *photo, *mask)?;
            if current.adjust.lens_blur_outside == *outside {
                return Ok(None);
            }
            let mut values = json!({"lens_blur_outside": outside});
            if current.adjust.lens_blur <= 0.0 {
                values["lens_blur"] = json!(50.0);
            }
            Ok(Some(("mask.adjust", json!({"id": mask, "values": values}))))
        }
        AdjustmentAction::InvertMask { photo, mask } => {
            active_mask(s, *photo, *mask)?;
            Ok(Some(("mask.invert", json!({"id": mask}))))
        }
        AdjustmentAction::DeleteMask { photo, mask } => {
            active_mask(s, *photo, *mask)?;
            Ok(Some(("mask.delete", json!({"id": mask}))))
        }
    }
}

fn edit_command(s: &Session, edit: &AdjustmentEdit) -> Result<Option<Command>, String> {
    match edit.event {
        EditEvent::Begin { label } => {
            let (_, _, current) = active_mask(s, edit.photo, edit.mask)?;
            match edit.target {
                EditTarget::Adjustment(..) => {}
                EditTarget::ComponentScalar { component, .. } | EditTarget::RadialFeather { component } => {
                    component_exists(&current, component)?;
                }
            }
            return Ok(Some(("develop.beginInteraction", json!({"label": label}))));
        }
        EditEvent::End | EditEvent::Cancel | EditEvent::Retire { .. } => {
            let cancel = !matches!(edit.event, EditEvent::End) && !matches!(edit.event, EditEvent::Retire { cancel: false });
            return finish_command(s, edit.photo, edit.interaction, cancel);
        }
        _ => {}
    }
    let (photo, _settings, current) = active_mask(s, edit.photo, edit.mask)?;
    let live_serial = match edit.event {
        EditEvent::Live { .. } => match owned_serial(s, photo, edit.interaction) {
            Some(serial) => Some(serial),
            None => return Ok(None),
        },
        EditEvent::Commit { .. } => match edit.interaction {
            Some(serial) => match owned_serial(s, photo, Some(serial)) {
                Some(serial) => Some(serial),
                None => return Ok(None),
            },
            None if edit.live => return Ok(None),
            None => None,
        },
        _ => None,
    };
    match edit.target {
        EditTarget::Adjustment(field) => match edit.event {
            EditEvent::Live { value } => {
                if !value.is_finite() {
                    return Ok(None);
                }
                Ok(Some(value_command(edit.mask, field, value, live_serial)))
            }
            EditEvent::Commit { value } => {
                if !value.is_finite() || (current_field_value(&current, field) - value).abs() <= 1e-12 {
                    return Ok(None);
                }
                Ok(Some(value_command(edit.mask, field, value, live_serial)))
            }
            _ => Ok(None),
        },
        EditTarget::ComponentScalar { component, field } => {
            component_exists(&current, component)?;
            match edit.event {
                EditEvent::Live { value } => {
                    if !value.is_finite() {
                        return Ok(None);
                    }
                    let shape = set_component_value(&mut current.clone(), component, field, value)?;
                    let command = ("mask.update", json!({"id": edit.mask, "component": component, "shape": shape}));
                    Ok(Some(with_interaction(command, live_serial)))
                }
                EditEvent::Commit { value } => {
                    if !value.is_finite() {
                        return Ok(None);
                    }
                    let item = current.components.get(component).ok_or("The editing target has changed")?;
                    if component_shape(&item.shape).scalar(field).is_some_and(|scalar| (scalar.value - value).abs() <= 1e-12) {
                        return Ok(None);
                    }
                    let shape = set_component_value(&mut current.clone(), component, field, value)?;
                    let command = ("mask.update", json!({"id": edit.mask, "component": component, "shape": shape}));
                    Ok(Some(with_interaction(command, live_serial)))
                }
                _ => Ok(None),
            }
        }
        EditTarget::RadialFeather { component } => {
            component_exists(&current, component)?;
            match edit.event {
                EditEvent::Live { value } | EditEvent::Commit { value } => {
                    if !value.is_finite() {
                        return Ok(None);
                    }
                    let mut next = current.clone();
                    let item = next.components.get_mut(component).ok_or("The editing target has changed")?;
                    let MaskShape::Radial { feather, .. } = &mut item.shape else {
                        return Err("The editing target has changed".into());
                    };
                    if matches!(edit.event, EditEvent::Commit { .. }) && (*feather - value).abs() <= 1e-12 {
                        return Ok(None);
                    }
                    *feather = value.clamp(0.0, 100.0);
                    let command = ("mask.update", json!({"id": edit.mask, "component": component, "shape": item.shape}));
                    Ok(Some(with_interaction(command, live_serial)))
                }
                _ => Ok(None),
            }
        }
    }
}

fn range_command(s: &Session, edit: &RangeEdit) -> Result<Option<Command>, String> {
    match edit.event {
        RangeEvent::End | RangeEvent::Cancel => {
            return finish_command(s, edit.photo, edit.interaction, matches!(edit.event, RangeEvent::Cancel));
        }
        RangeEvent::Begin { label } => {
            let (_, _, current) = active_mask(s, edit.photo, edit.mask)?;
            component_exists(&current, edit.component)?;
            return Ok(Some(("develop.beginInteraction", json!({"label": label}))));
        }
        _ => {}
    }
    let (photo, _settings, current) = active_mask(s, edit.photo, edit.mask)?;
    let serial = match edit.interaction {
        Some(serial) => match owned_serial(s, photo, Some(serial)) {
            Some(serial) => Some(serial),
            None => return Ok(None),
        },
        None => None,
    };
    let item = current.components.get(edit.component).ok_or("The editing target has changed")?;
    match edit.event {
        RangeEvent::SetLuminance { lo, hi } => {
            if serial.is_none() {
                return Ok(None);
            }
            let MaskShape::LuminanceRange { lo_feather, hi_feather, .. } = item.shape else {
                return Err("The editing target has changed".into());
            };
            if !lo.is_finite() || !hi.is_finite() || !(0.0..=1.0).contains(&lo) || !(0.0..=1.0).contains(&hi) || lo >= hi {
                return Err("Choose a non-empty luminance range".into());
            }
            let shape = MaskShape::LuminanceRange { lo, hi, lo_feather, hi_feather };
            if shape == item.shape {
                return Ok(None);
            }
            let command = ("mask.update", json!({"id": edit.mask, "component": edit.component, "shape": shape}));
            Ok(Some(with_interaction(command, serial)))
        }
        RangeEvent::SetDepth { lo, hi, feather } => {
            if serial.is_none() {
                return Ok(None);
            }
            if !matches!(item.shape, MaskShape::DepthRange { .. }) {
                return Err("The editing target has changed".into());
            }
            if !lo.is_finite() || !hi.is_finite() || !feather.is_finite() || !(0.0..=1.0).contains(&lo) || !(0.0..=1.0).contains(&hi) || lo >= hi {
                return Err("Choose a non-empty depth range".into());
            }
            let shape = MaskShape::DepthRange { lo, hi, feather: feather.clamp(0.0, 1.0) };
            if shape == item.shape {
                return Ok(None);
            }
            let command = ("mask.update", json!({"id": edit.mask, "component": edit.component, "shape": shape}));
            Ok(Some(with_interaction(command, serial)))
        }
        RangeEvent::SetObjectBounds { bounds } => {
            let MaskShape::Object { bounds: current_bounds, .. } = item.shape else {
                return Err("The editing target has changed".into());
            };
            if !bounds.iter().all(|v| v.is_finite() && (0.0..=1.0).contains(v)) || bounds[0] >= bounds[2] || bounds[1] >= bounds[3] {
                return Err("Choose a non-empty rectangle inside the photo".into());
            }
            let _ = current_bounds;
            let command = ("mask.objectBox", json!({"id": edit.mask, "component": edit.component, "bounds": bounds}));
            Ok(Some(with_interaction(command, serial)))
        }
        RangeEvent::ClearObjectBounds => {
            let mut next = current.clone();
            let entry = next.components.get_mut(edit.component).ok_or("The editing target has changed")?;
            let MaskShape::Object { bounds, .. } = &mut entry.shape else {
                return Err("The editing target has changed".into());
            };
            if bounds.is_none() {
                return Ok(None);
            }
            *bounds = None;
            Ok(Some(("mask.update", json!({"id": edit.mask, "component": edit.component, "shape": entry.shape}))))
        }
        RangeEvent::ClearColorSamples => {
            let mut next = current.clone();
            let entry = next.components.get_mut(edit.component).ok_or("The editing target has changed")?;
            let MaskShape::ColorRange { samples, refine } = &mut entry.shape else {
                return Err("The editing target has changed".into());
            };
            if samples.is_empty() {
                return Ok(None);
            }
            *samples = Vec::new();
            let shape = MaskShape::ColorRange { samples: Vec::new(), refine: *refine };
            Ok(Some(("mask.update", json!({"id": edit.mask, "component": edit.component, "shape": shape}))))
        }
        RangeEvent::Invert => Ok(Some(("mask.component", json!({"id": edit.mask, "component": edit.component, "action": "invert"})))),
        RangeEvent::Begin { .. } | RangeEvent::End | RangeEvent::Cancel => Ok(None),
    }
}

/// Map overlay state actions to registered view commands. Opacity remains view-owned.
pub fn overlay_command(s: &Session, action: &OverlayAction) -> Result<Option<Command>, String> {
    let photo = action.photo();
    active_photo(s, photo)?;
    Ok(match action {
        OverlayAction::SetShown { show, .. } => Some(("view.maskOverlay", json!({"show": show}))),
        OverlayAction::SetMode { mode, .. } => Some(("view.maskOverlayMode", json!({"mode": mode.name()}))),
        OverlayAction::SetColor { color, .. } => Some(("view.maskOverlayColor", json!({"color": color}))),
        OverlayAction::SetPins { show, .. } => Some(("view.maskPins", json!({"show": show}))),
        OverlayAction::ToggleAll { .. } => Some(("view.maskOverlayAll", json!({}))),
        OverlayAction::SetOpacity { .. } => None,
    })
}

/// Validate the owner of a host-owned brush preference change.
pub fn brush_command(s: &Session, action: &BrushAction) -> Result<Option<Command>, String> {
    let owner = action.owner();
    active_mask(s, owner.photo, owner.mask)?;
    Ok(None)
}

pub fn brush_value(field: BrushField, value: f64) -> f32 {
    match field {
        BrushField::Size => (value / 400.0) as f32,
        BrushField::Feather | BrushField::Flow | BrushField::Density => value as f32,
    }
}

pub fn component_scalar(shape: &ComponentShape, field: ComponentField) -> Option<ComponentScalar> {
    shape.scalar(field)
}

pub fn overlay_mode(name: &str) -> OverlayMode {
    OverlayMode::parse(name).unwrap_or_default()
}

pub fn overlay_mode_name(mode: OverlayMode) -> &'static str {
    mode.name()
}
