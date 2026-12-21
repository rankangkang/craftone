//! Batch Convert Negative and Measure Selection as a Roll run through typed runtime tasks.

use lightcraft_workspace_runtime::negative::{self, Outcome, Start};
use serde_json::Value;

use crate::{CommandError, LightcraftApp};

/// The activity row of a conversion of several photos.
pub const CONVERT_LABEL: &str = "Converting negatives";
/// The activity row of a roll measurement.
pub const ROLL_LABEL: &str = "Measuring the roll";

/// `develop.negative` of several photos and `develop.negativeRoll` from the app: the frames are read in the
/// background → `{pending: true, photos, frames}`. `None` hands the command to the engine: with `wait: true`, or when it
/// is not a conversion of several photos.
pub(crate) fn command(app: &mut LightcraftApp, id: &str, p: &Value) -> Option<Result<Value, String>> {
    let busy = app.tasks.is_running(CONVERT_LABEL) || app.tasks.is_running(ROLL_LABEL);
    let job = match negative::prepare(app.runtime_mut().session_mut(), id, p, busy) {
        Ok(Start::Background(job)) => *job,
        Ok(Start::Inline) => return None,
        Ok(Start::Busy) => {
            return Some(Err(crate::i18n::tr("A negative conversion or roll measurement is already running").to_string()));
        }
        Err(e) => return Some(Err(e)),
    };
    let label = if id == "develop.negativeRoll" { ROLL_LABEL } else { CONVERT_LABEL };
    let reply = job.reply();
    Some(crate::tasks::submit(app, label, crate::tasks::Work::Negative(job), Default::default()).map(|()| reply))
}

pub(crate) fn present(app: &mut LightcraftApp, ctx: &egui::Context, outcome: Outcome) {
    match outcome {
        Outcome::Stopped { id } => {
            let message = if id == "develop.negativeRoll" {
                crate::i18n::tr("Measuring the roll stopped, nothing was changed")
            } else {
                crate::i18n::tr("Converting negatives stopped, nothing was changed")
            };
            app.toast(ctx, message);
        }
        Outcome::Applied { id, params, result } => {
            let r = result.map_err(CommandError::from);
            app.after_command(id, &params, &r);
            if let Err(e) = r {
                app.toast_error(ctx, e.message);
            }
        }
    }
}
