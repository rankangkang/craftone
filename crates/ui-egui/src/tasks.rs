//! Background tasks for commands whose file-system work can take long on a slow or offline drive
//! (Find Missing Photos walking a folder, listing the auto-import folder…): the work runs on a
//! worker thread and its result is applied on the UI thread between frames, so the window keeps
//! answering. Imports, scans, exports and preview builds have their own tasks with progress. A task the user started
//! (Find Missing Photos) shows in the activity stack while it runs; quiet ones (the auto-import listing) don't.

use std::sync::mpsc::{Receiver, TryRecvError, channel};

use crate::LightcraftApp;

/// Workers can request a frame without knowing the window or gaining access
/// to the session.
pub(crate) fn waker(ctx: &egui::Context) -> std::task::Waker {
    struct Repaint(egui::Context);
    impl std::task::Wake for Repaint {
        fn wake(self: std::sync::Arc<Self>) {
            self.0.request_repaint()
        }
        fn wake_by_ref(self: &std::sync::Arc<Self>) {
            self.0.request_repaint()
        }
    }
    std::sync::Arc::new(Repaint(ctx.clone())).into()
}

use crate::panels::library_problem;
use lightcraft_workspace_runtime::maintenance::Report;

// Only these platform operations can run outside the session adapter.
// Their results carry no executable code or access to the application.
pub(crate) enum System {
    Recent(library_problem::CheckPath, String),
    Reveal(crate::RevealManyFn, Vec<String>),
    #[cfg(target_os = "linux")]
    Open(crate::OpenModelFolderFn, String),
    #[cfg(test)]
    Blocked(Receiver<()>),
}
enum Finish {
    Recent(String, Option<library_problem::Unavailable>),
    Reveal(Result<crate::Revealed, String>),
    #[cfg(target_os = "linux")]
    Open(Result<(), String>),
    #[cfg(test)]
    Unblocked,
}

pub(crate) use lightcraft_workspace_runtime::worker::Work;
use lightcraft_workspace_runtime::worker::{Running, Update};

#[derive(Default)]
pub(crate) struct Presentation {
    pub preview: Option<egui::Id>,
    pub reply: Option<std::sync::mpsc::Sender<serde_json::Value>>,
    #[cfg(not(target_arch = "wasm32"))]
    pub copy: Option<crate::menus::archive::Action>,
}
enum Receipt {
    Host(Receiver<Finish>, Option<lightcraft_engine::activity::TaskGuard>),
    Workspace(Running, Presentation),
}
struct Task {
    #[cfg(test)]
    ready_at: Option<web_time::Instant>,
    label: String,
    receipt: Receipt,
}

pub(crate) fn submit(app: &mut LightcraftApp, label: &str, work: Work, presentation: Presentation) -> Result<(), String> {
    #[cfg(test)]
    let delay =
        if matches!(&work, Work::Check(lightcraft_workspace_runtime::maintenance::Check::Find(..))) { app.ui.find_missing_test_delay } else { None };
    let running = work.start(app.runtime().session(), label, app.tasks.repaint.as_ref().map(waker))?;
    app.tasks.running.push(Task {
        #[cfg(test)]
        ready_at: delay.map(|duration| web_time::Instant::now() + duration),
        label: label.to_owned(),
        receipt: Receipt::Workspace(running, presentation),
    });
    Ok(())
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn watch(app: &mut LightcraftApp, label: &str, folder: String) -> Result<(), String> {
    let running = Running::watch(app.runtime().session(), label, folder, app.tasks.repaint.as_ref().map(waker))?;
    app.tasks.running.push(Task {
        #[cfg(test)]
        ready_at: None,
        label: label.to_owned(),
        receipt: Receipt::Workspace(running, Presentation::default()),
    });
    Ok(())
}

fn present(app: &mut LightcraftApp, ctx: &egui::Context, update: Update, route: Presentation) {
    match update {
        Update::Obsolete => {}
        Update::Check(result) => match result {
            Report::Raw(r) => crate::recheck::finish(app, ctx, r),
            Report::Lenses(r) => crate::lens_db::finish(app, ctx, r),
            Report::Find(plan) => crate::menus::find_missing_done(app, ctx, plan, route.reply),
            Report::Missing { library, snapshot, complete, result } => crate::missing_sweep::finish(app, library, snapshot, complete, result),
        },
        Update::Target(token, read) => crate::panels::detail::target::sampled(app, ctx, token, *read),
        Update::Highlights(sample, target) => crate::panels::masking::sampled(app, ctx, *sample, target),
        Update::Camera(Some(report)) => app.ui.camera_report = Some(report),
        Update::Camera(None) => app.toast(ctx, crate::i18n::tr("Library changed. Camera report discarded.")),
        #[cfg(not(target_arch = "wasm32"))]
        Update::Folder(listing) => app.listed_folder(listing),
        Update::Transfer(result) => crate::transfer::present(app, ctx, result, route.preview),
        Update::Reload(count, result) => crate::reload::present(app, ctx, count, result),
        Update::Similar(end) => crate::find_similar::present(app, ctx, end, route.reply),
        Update::Negative(outcome) => crate::negative_task::present(app, ctx, outcome),
        Update::ExportFolder(result) => crate::menus::export_previous_present(app, ctx, result),
        Update::Auto(result) => crate::auto_settings::present(app, ctx, result),
        Update::Outputs(result) => crate::export_task::present(app, ctx, result),
        #[cfg(not(target_arch = "wasm32"))]
        Update::Copy(result) => crate::menus::archive::present(app, ctx, result, route.copy),
    }
}

/// The background tasks in flight.
#[derive(Default)]
pub struct Tasks {
    running: Vec<Task>,
    /// Repaints the window when a task finishes (set every frame).
    pub(crate) repaint: Option<egui::Context>,
}

impl Tasks {
    pub fn is_empty(&self) -> bool {
        self.running.is_empty()
    }

    /// What is running (`ui.inspect` → `tasks`).
    pub fn labels(&self) -> Vec<String> {
        self.running.iter().map(|t| t.label.clone()).collect()
    }

    pub fn is_running(&self, label: &str) -> bool {
        self.running.iter().any(|t| t.label == label)
    }
}

pub(crate) fn system(app: &mut LightcraftApp, label: &str, work: System) -> Result<(), String> {
    let kind = match &work {
        System::Recent(..) => Some("library"),
        System::Reveal(..) => Some("revealFiles"),
        #[cfg(target_os = "linux")]
        System::Open(..) => Some("openModelFolder"),
        #[cfg(test)]
        System::Blocked(..) => None,
    };
    let guard = kind.map(|k| app.runtime().session().activity.start(k, label, lightcraft_engine::activity::Cancel::No));
    let (tx, rx) = channel::<Finish>();
    let repaint = app.tasks.repaint.clone();
    let job = move || {
        let result = match work {
            System::Recent(check, path) => {
                let why = check(&path);
                Finish::Recent(path, why)
            }
            System::Reveal(reveal, paths) => Finish::Reveal(reveal(&paths)),
            #[cfg(target_os = "linux")]
            System::Open(open, path) => Finish::Open(open(&path)),
            #[cfg(test)]
            System::Blocked(rx) => {
                let _ = rx.recv();
                Finish::Unblocked
            }
        };
        let _ = tx.send(result);
        if let Some(c) = repaint {
            c.request_repaint();
        }
    };
    #[cfg(not(target_arch = "wasm32"))]
    std::thread::Builder::new().name(format!("lc-task-{label}")).spawn(job).map_err(|e| format!("{label}: could not start: {e}"))?;
    #[cfg(target_arch = "wasm32")]
    job();
    app.tasks.running.push(Task {
        #[cfg(test)]
        ready_at: None,
        label: label.to_string(),
        receipt: Receipt::Host(rx, guard),
    });
    Ok(())
}

/// Apply finished tasks (called every frame).
pub fn poll(app: &mut LightcraftApp, ctx: &egui::Context) {
    app.tasks.repaint = Some(ctx.clone());
    let mut i = 0;
    while i < app.tasks.running.len() {
        #[cfg(test)]
        if app.tasks.running[i].ready_at.is_some_and(|when| when > web_time::Instant::now()) {
            i += 1;
            continue;
        }
        enum Ready {
            Host(Finish),
            Workspace(Update, Presentation),
        }
        let result = {
            let (runtime, tasks) = app.split_runtime_tasks();
            match &mut tasks.running[i].receipt {
                Receipt::Host(rx, _guard) => rx.try_recv().map(Ready::Host),
                Receipt::Workspace(job, route) => job.poll(runtime.session_mut()).map(|update| Ready::Workspace(update, std::mem::take(route))),
            }
        };
        match result {
            Ok(ready) => {
                app.tasks.running.remove(i);
                match ready {
                    Ready::Host(finish) => match finish {
                        Finish::Recent(path, why) => library_problem::checked(app, ctx, path, why),
                        Finish::Reveal(Ok(crate::Revealed::All)) => {}
                        Finish::Reveal(Ok(crate::Revealed::OneFolder { folder, missed })) => {
                            app.toast(ctx, crate::menus::partial_reveal_text(&folder, missed))
                        }
                        Finish::Reveal(Err(e)) => app.toast_error(ctx, e),
                        #[cfg(target_os = "linux")]
                        Finish::Open(r) => {
                            if let Err(e) = r {
                                app.toast_error(ctx, e)
                            }
                        }
                        #[cfg(test)]
                        Finish::Unblocked => {}
                    },
                    Ready::Workspace(update, route) => present(app, ctx, update, route),
                }
            }
            Err(TryRecvError::Empty) => i += 1,
            Err(TryRecvError::Disconnected) => {
                // the worker died (a panic, already logged)
                let t = app.tasks.running.remove(i);
                app.toast(ctx, crate::i18n::tr_format!("{} failed", t.label));
            }
        }
    }
    if !app.tasks.is_empty() {
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
    }
}

/// Wait for every task and apply it (tests, and commands asked to `wait`). `false` on timeout.
pub fn wait(app: &mut LightcraftApp, ctx: &egui::Context, timeout: std::time::Duration) -> bool {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let t0 = std::time::Instant::now();
        loop {
            poll(app, ctx);
            if app.tasks.is_empty() {
                return true;
            }
            if t0.elapsed() > timeout {
                return false;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }
    #[cfg(target_arch = "wasm32")]
    {
        // tasks ran inline: their results are already waiting
        let _ = timeout;
        poll(app, ctx);
        app.tasks.is_empty()
    }
}

/// Wait for a specific task by label and apply finished tasks. Returns `true` once the labeled
/// task finishes (or is removed), or `false` on timeout. Other background tasks may continue running.
pub fn wait_for(app: &mut LightcraftApp, ctx: &egui::Context, label: &str, timeout: std::time::Duration) -> bool {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let t0 = std::time::Instant::now();
        loop {
            poll(app, ctx);
            if !app.tasks.is_running(label) {
                return true;
            }
            if t0.elapsed() > timeout {
                return false;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = timeout;
        poll(app, ctx);
        !app.tasks.is_running(label)
    }
}
