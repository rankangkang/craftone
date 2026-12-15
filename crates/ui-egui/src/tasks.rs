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

/// Applies a task's result to the app (on the UI thread).
type Finish = Box<dyn FnOnce(&mut LightcraftApp, &egui::Context) + Send>;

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
    label: String,
    receipt: Receipt,
}

pub(crate) fn submit(app: &mut LightcraftApp, label: &str, work: Work, presentation: Presentation) -> Result<(), String> {
    let running = work.start(&app.session, label, app.tasks.repaint.as_ref().map(waker))?;
    app.tasks.running.push(Task { label: label.to_owned(), receipt: Receipt::Workspace(running, presentation) });
    Ok(())
}

fn present(app: &mut LightcraftApp, ctx: &egui::Context, update: Update, route: Presentation) {
    match update {
        Update::Obsolete => {}
        Update::Transfer(result) => crate::transfer::present(app, ctx, result, route.preview),
        Update::Reload(count, result) => crate::reload::present(app, ctx, count, result),
        Update::Similar(end) => crate::find_similar::present(app, ctx, end, route.reply),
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

/// Run `work` on a worker thread, then `done(app, ctx, result)` on the UI thread (in the browser
/// build, which has no threads, `work` runs at once and `done` on the next frame). With `kind`, the
/// activity stack shows `label` meanwhile, without a count and without ✕ (the work can't be stopped).
pub fn spawn<T: Send + 'static>(
    app: &mut LightcraftApp,
    label: &str,
    kind: Option<&'static str>,
    work: impl FnOnce() -> T + Send + 'static,
    done: impl FnOnce(&mut LightcraftApp, &egui::Context, T) + Send + 'static,
) -> Result<(), String> {
    let guard = kind.map(|k| app.session.activity.start(k, label, lightcraft_engine::activity::Cancel::No));
    start(app, label, guard, work, done)
}

/// [`spawn`] for a task with progress that can stop: its row (`kind`, `label`) adopts `cancel`,
/// the flag `work` checks, so the row's ✕ and `activity.cancel` stop it; `work` reports progress
/// through the handle it is given.
pub fn spawn_tracked<T: Send + 'static>(
    app: &mut LightcraftApp,
    label: &str,
    kind: &'static str,
    cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
    work: impl FnOnce(lightcraft_engine::activity::TaskHandle) -> T + Send + 'static,
    done: impl FnOnce(&mut LightcraftApp, &egui::Context, T) + Send + 'static,
) -> Result<(), String> {
    let guard = app.session.activity.start(kind, label, lightcraft_engine::activity::Cancel::Flag(cancel));
    let handle = guard.handle();
    start(app, label, Some(guard), move || work(handle), done)
}

/// Run `work` on a worker thread and list it in `app.tasks` with its activity row (if any).
fn start<T: Send + 'static>(
    app: &mut LightcraftApp,
    label: &str,
    guard: Option<lightcraft_engine::activity::TaskGuard>,
    work: impl FnOnce() -> T + Send + 'static,
    done: impl FnOnce(&mut LightcraftApp, &egui::Context, T) + Send + 'static,
) -> Result<(), String> {
    let (tx, rx) = channel::<Finish>();
    let repaint = app.tasks.repaint.clone();
    let job = move || {
        let t = work();
        let _ = tx.send(Box::new(move |app: &mut LightcraftApp, ctx: &egui::Context| done(app, ctx, t)));
        if let Some(c) = repaint {
            c.request_repaint();
        }
    };
    #[cfg(not(target_arch = "wasm32"))]
    std::thread::Builder::new().name(format!("lc-task-{label}")).spawn(job).map_err(|e| format!("{label}: could not start: {e}"))?;
    #[cfg(target_arch = "wasm32")]
    job();
    app.tasks.running.push(Task { label: label.to_string(), receipt: Receipt::Host(rx, guard) });
    Ok(())
}

/// Apply finished tasks (called every frame).
pub fn poll(app: &mut LightcraftApp, ctx: &egui::Context) {
    app.tasks.repaint = Some(ctx.clone());
    let mut i = 0;
    while i < app.tasks.running.len() {
        enum Ready {
            Host(Finish),
            Workspace(Update, Presentation),
        }
        let result = match &mut app.tasks.running[i].receipt {
            Receipt::Host(rx, _guard) => rx.try_recv().map(Ready::Host),
            Receipt::Workspace(job, route) => job.poll(&mut app.session).map(|update| Ready::Workspace(update, std::mem::take(route))),
        };
        match result {
            Ok(ready) => {
                app.tasks.running.remove(i);
                match ready {
                    Ready::Host(finish) => finish(app, ctx),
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
