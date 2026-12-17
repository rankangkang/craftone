//! Batch Convert Negative and Measure Selection as a Roll read frames on a worker thread.
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use lightcraft_engine::{
    Session,
    activity::TaskHandle,
    cmd::negative::{ConvertPlan, ConvertRun, RollPlan, RollRun},
};
use serde_json::{Value, json};

const CONVERT_KIND: &str = "convertNegatives";
const ROLL_KIND: &str = "measureRoll";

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
