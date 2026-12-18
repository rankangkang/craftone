//! Batch Convert Negative and Measure Selection as a Roll read frames on a worker thread.
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use lightcraft_engine::{
    Session,
    activity::TaskHandle,
    cmd::negative::{ConvertPlan, ConvertRun, RollPlan, RollRun},
    develop::{DevelopSettings, controls},
};
use lightcraft_workspace_api::{
    PhotoRef,
    edit::EditPhase,
    negative::{ADVANCED, Action, Change, Edit, LOOKS, Model, Picker, SIMPLE, TONES, WBS},
};
use serde_json::{Value, json};

const CONVERT_KIND: &str = "convertNegatives";
const ROLL_KIND: &str = "measureRoll";

pub type Command = (&'static str, Value);

pub enum Start {
    Inline,
    Busy,
    Background(Box<Job>),
}

enum Work {
    Convert(ConvertPlan),
    Roll(RollPlan),
}

pub struct Job {
    params: Value,
    cancel: Arc<AtomicBool>,
    work: Work,
}

impl Job {
    pub fn kind(&self) -> &'static str {
        match &self.work {
            Work::Convert(_) => CONVERT_KIND,
            Work::Roll(_) => ROLL_KIND,
        }
    }

    pub(crate) fn cancel(&self) -> Arc<AtomicBool> {
        self.cancel.clone()
    }

    pub fn reply(&self) -> Value {
        match &self.work {
            Work::Convert(plan) => json!({"pending": true, "photos": plan.photos(), "frames": plan.frames()}),
            Work::Roll(plan) => json!({"pending": true, "frames": plan.frames()}),
        }
    }

    pub fn run(self, task: TaskHandle) -> Finished {
        let Job { params, cancel, work } = self;
        let progress = |done, total| task.progress(done, total);
        match work {
            Work::Convert(plan) => {
                let run = plan.run(&cancel, &progress);
                Finished { id: "develop.negative", params, cancel, work: FinishedWork::Convert(run) }
            }
            Work::Roll(plan) => {
                let run = plan.run(&cancel, &progress);
                Finished { id: "develop.negativeRoll", params, cancel, work: FinishedWork::Roll(run) }
            }
        }
    }
}

pub fn prepare(session: &mut Session, id: &str, p: &Value, busy: bool) -> Result<Start, String> {
    let roll = id == "develop.negativeRoll";
    if !(roll || id == "develop.negative") || p.get("wait").and_then(Value::as_bool) == Some(true) {
        return Ok(Start::Inline);
    }
    if !roll && p.get("photos").and_then(Value::as_array).is_none_or(|photos| photos.len() < 2) {
        return Ok(Start::Inline);
    }
    if !roll && session.active().is_none() {
        return Ok(Start::Inline);
    }
    if busy {
        return Ok(Start::Busy);
    }
    let cancel = Arc::new(AtomicBool::new(false));
    if roll {
        let plan = RollPlan::new(session, p).map_err(|e| e.to_string())?;
        return Ok(Start::Background(Box::new(Job { params: p.clone(), cancel, work: Work::Roll(plan) })));
    }
    let plan = ConvertPlan::new(session, p).map_err(|e| e.to_string())?;
    if plan.photos() < 2 {
        return Ok(Start::Inline);
    }
    Ok(Start::Background(Box::new(Job { params: p.clone(), cancel, work: Work::Convert(plan) })))
}

enum FinishedWork {
    Convert(Option<ConvertRun>),
    Roll(Option<RollRun>),
}

pub struct Finished {
    id: &'static str,
    params: Value,
    cancel: Arc<AtomicBool>,
    work: FinishedWork,
}

impl Finished {
    pub fn finish(self, session: &mut Session) -> Outcome {
        let Self { id, params, cancel, work } = self;
        if cancel.load(Ordering::Relaxed) {
            return Outcome::Stopped { id };
        }
        let result = match work {
            FinishedWork::Convert(Some(run)) => session.execute_fn(id, |s| run.apply(s)),
            FinishedWork::Roll(Some(run)) => session.execute_fn(id, |s| run.apply(s)),
            _ => return Outcome::Stopped { id },
        };
        Outcome::Applied { id, params, result }
    }
}

pub enum Outcome {
    Stopped { id: &'static str },
    Applied { id: &'static str, params: Value, result: lightcraft_engine::Result<Value> },
}

struct Snapshot {
    photo: PhotoRef,
    revision: u64,
    active: Option<lightcraft_engine::catalog::PhotoId>,
    settings: Arc<DevelopSettings>,
    selection_count: usize,
    view: Arc<Model>,
}

/// Bounded single-snapshot cache for the Convert Negative panel.
#[derive(Default)]
pub struct Cache {
    snapshot: Option<Snapshot>,
}

impl Cache {
    pub fn read(&mut self, s: &Session, photo: PhotoRef) -> Option<Arc<Model>> {
        let id = crate::photos::resolve(s, photo).ok()?;
        let settings = s.develop_of(id)?;
        let revision = s.catalog.revision;
        let active = s.active();
        let selection_count = s.selected().len();
        if let Some(old) = &self.snapshot
            && old.photo == photo
            && old.revision == revision
            && old.active == active
            && old.selection_count == selection_count
            && Arc::ptr_eq(&old.settings, &settings)
        {
            return Some(old.view.clone());
        }
        let view = Arc::new(build(s, id, photo, &settings, selection_count)?);
        self.snapshot = Some(Snapshot { photo, revision, active, settings, selection_count, view: view.clone() });
        Some(view)
    }
}

fn encode(c: [f64; 3]) -> [u8; 3] {
    c.map(|v| (lightcraft_engine::color::transfer::linear_to_srgb(v.clamp(0.0, 1.0) as f32) * 255.0).round() as u8)
}

fn option_label(options: &[(&'static str, &'static str)], name: &str) -> &'static str {
    options.iter().find(|(key, _)| *key == name).map_or("", |(_, label)| *label)
}

fn slider(d: &DevelopSettings, id: &'static str) -> Option<lightcraft_workspace_api::edit::Slider> {
    let spec = controls::find(id)?;
    let value = controls::get(d, id).unwrap_or(spec.default);
    Some(crate::edit::slider(spec, value, true))
}

fn build(s: &Session, id: lightcraft_engine::catalog::PhotoId, photo: PhotoRef, d: &DevelopSettings, selection_count: usize) -> Option<Model> {
    s.catalog.photo(id)?;
    let n = &d.negative;
    let preset = lightcraft_engine::pipeline::negative::preset_of(n);
    let hidden = n.enabled && !d.section_enabled("negative");
    let shown = n.enabled && !hidden;
    Some(Model {
        photo,
        active: s.active() == Some(id),
        enabled: n.enabled,
        advanced: n.advanced,
        hidden,
        shown,
        preset: preset.name.to_owned(),
        presets: lightcraft_engine::pipeline::negative::film::PRESETS.iter().map(|p| p.name).collect(),
        base: n.base,
        base_rgb: n.base.map(encode),
        base_fallback: if n.measured.is_some() { "Measured" } else { "From Preset" },
        gray: n.gray,
        gray_rgb: n.gray.map(encode),
        gray_fallback: "None",
        measure_neutral: n.measure_neutral,
        tone: n.tone.clone(),
        tone_default: option_label(&TONES, preset.tone.name()),
        look: n.look.clone(),
        look_default: option_label(&LOOKS, preset.look.name()),
        wb: n.wb.clone(),
        border_percent: (n.measure_border * 1e8).round() / 1e6,
        simple: SIMPLE.iter().filter_map(|id| slider(d, id)).collect(),
        advanced_rows: ADVANCED.iter().filter_map(|id| slider(d, id)).collect(),
        selection_count,
    })
}

/// Uncached read for adapters and tests.
pub fn read(s: &Session, photo: PhotoRef) -> Option<Model> {
    let id = crate::photos::resolve(s, photo).ok()?;
    let d = s.develop_of(id)?;
    build(s, id, photo, &d, s.selected().len())
}

/// Whether the active photo converts and shows its Film Base and Gray Point rows.
pub fn selectors_available(s: &Session) -> bool {
    s.active().and_then(|id| s.develop_of(id)).is_some_and(|d| d.negative.enabled && d.negative.advanced && d.section_enabled("negative"))
}

fn active_photo(s: &Session, photo: PhotoRef) -> Result<lightcraft_engine::catalog::PhotoId, String> {
    let id = crate::photos::resolve(s, photo)?;
    if s.active() != Some(id) {
        return Err("The editing target has changed".into());
    }
    Ok(id)
}

fn live_interaction(s: &Session, id: lightcraft_engine::catalog::PhotoId, interaction: Option<u64>) -> Result<(), String> {
    let serial = interaction.ok_or("The editing target has changed")?;
    if s.interaction_serial() != Some(serial) || s.interaction.as_ref().is_none_or(|interaction| interaction.photo != id) {
        return Err("The editing target has changed".into());
    }
    Ok(())
}

fn edit_commands(s: &Session, edit: &Edit) -> Result<Vec<Command>, String> {
    let id = active_photo(s, edit.photo)?;
    if !SIMPLE.contains(&edit.control) && !ADVANCED.contains(&edit.control) {
        return Err("Unknown negative control".into());
    }
    match edit.phase {
        EditPhase::End => {
            live_interaction(s, id, edit.interaction)?;
            return Ok(vec![("develop.endInteraction", json!({}))]);
        }
        EditPhase::Cancel => {
            live_interaction(s, id, edit.interaction)?;
            return Ok(vec![("develop.cancelInteraction", json!({}))]);
        }
        _ => {}
    }
    if !edit.value.is_finite() {
        return Err("The editing target has changed".into());
    }
    let spec = controls::find(edit.control).ok_or("Unknown negative control")?;
    let value = spec.clamp(edit.value);
    let set = ("develop.set", json!({"control": edit.control, "value": value}));
    match edit.phase {
        EditPhase::Begin => Ok(vec![("develop.beginInteraction", json!({"label": spec.label}))]),
        EditPhase::Set => Ok(vec![("develop.beginInteraction", json!({"label": spec.label})), set, ("develop.endInteraction", json!({}))]),
        EditPhase::Direct => Ok(vec![set]),
        EditPhase::Live | EditPhase::Commit => {
            live_interaction(s, id, edit.interaction)?;
            if edit.phase == EditPhase::Commit { Ok(vec![set, ("develop.endInteraction", json!({}))]) } else { Ok(vec![set]) }
        }
        EditPhase::End | EditPhase::Cancel => Err("The editing target has changed".into()),
    }
}

fn set_commands(s: &Session, photo: PhotoRef, change: &Change) -> Result<Vec<Command>, String> {
    let id = active_photo(s, photo)?;
    let d = s.develop_of(id).ok_or("The editing target has changed")?;
    let params = match change {
        Change::Enabled(on) => json!({"on": on}),
        Change::Advanced(on) => json!({"advanced": on, "on": d.negative.enabled}),
        Change::Preset(name) => {
            if !lightcraft_engine::pipeline::negative::film::PRESETS.iter().any(|p| p.name == name) {
                return Err(format!("Unknown film preset `{name}`"));
            }
            json!({"preset": name})
        }
        Change::Balance(balance) => json!({"balance": balance.name()}),
        Change::Tone(tone) => {
            if tone.as_deref().is_some_and(|tone| !TONES.iter().any(|(key, _)| *key == tone)) {
                return Err("Unknown negative tone".into());
            }
            json!({"tone": tone.as_deref().unwrap_or_default()})
        }
        Change::Look(look) => {
            if look.as_deref().is_some_and(|look| !LOOKS.iter().any(|(key, _)| *key == look)) {
                return Err("Unknown negative look".into());
            }
            json!({"look": look.as_deref().unwrap_or_default()})
        }
        Change::Wb(wb) => {
            if !WBS.iter().any(|(key, _)| *key == wb) {
                return Err("Unknown negative white balance".into());
            }
            json!({"wb": wb})
        }
        Change::ClearBase => json!({"clearBase": true}),
        Change::ClearGray => json!({"clearGray": true}),
        Change::Measure => json!({"measure": true}),
        Change::MeasureRoll => {
            if s.selected().len() <= 1 {
                return Err("Select several photos to measure them as a roll".into());
            }
            return Ok(vec![("develop.negativeRoll", json!({}))]);
        }
    };
    Ok(vec![("develop.negative", params)])
}

/// Map one typed Convert Negative action to its registered command.
pub fn commands(s: &Session, action: &Action) -> Result<Vec<Command>, String> {
    match action {
        Action::Set { photo, change } => set_commands(s, *photo, change),
        Action::ArmSelector { photo, picker } => {
            active_photo(s, *photo)?;
            if !selectors_available(s) {
                return Err("The active photo's Convert Negative conversion must be on, shown and in Advanced".into());
            }
            let id = match picker {
                Picker::Base => "tool.negBase",
                Picker::Gray => "tool.negGray",
            };
            Ok(vec![(id, json!({}))])
        }
        Action::ClearTool => Ok(Vec::new()),
        Action::Done => Ok(vec![("tool.done", json!({}))]),
        Action::Edit(edit) => edit_commands(s, edit),
    }
}
