//! The slideshow (View ▸ Slideshow, ⌥⌘↩): the photos in view, full screen, played with the
//! library's Playback settings (`slideshow.playback`: slide and fade durations, fade colour,
//! random order, repeat, preparing previews in advance, manual slideshow, pan and zoom).
//!
//! The timeline is [`lightcraft_engine::slideshow::Playback`] (no egui, tested on its own); this
//! module renders the slides, draws the frame it asks for and the playback controls.
//!
//! Smooth transitions: every slide is rendered into its own texture ([`Slot::Slide`]) off the UI
//! thread. With "prepare previews" on, the next [`AHEAD`] slides are requested as soon as a slide
//! comes up, so they are ready long before they are due; a fade then only draws two textures
//! that already exist (no render, no upload inside the fade). The timeline does not start a
//! transition until the next slide's texture exists ([`ready`]): the current slide is held
//! instead of flashing a stand-in. With it off, a slide is rendered when it is due.
//!
//! Which picture a slide shows comes from one place, [`slide_job`]: the photo itself with the
//! plain layout, else the slide composed with the library's layout (`slideshow.layout`: margins,
//! zoom to fill, stroke, shadow, backdrop) by `lightcraft-slideshow` on the render worker. A
//! composed slide is a screen-sized texture; the playback (fades, controls) is the same.
//!
//! Title screens (`slideshow.titles`: the intro before the first photo, the ending after the last
//! one) are slides of the same timeline ([`Item::Title`]): composed at the screen's pixels on a
//! render worker ([`crate::render::Renderer::request_title`]), prepared ahead, waited for and
//! faded like photo slides. They never move the selection, and the controls show "Intro" / "End"
//! in place of "n / N" while one is up (titles aren't photos, so N stays the number of photos).
//!
//! Pan and zoom ([`Playback::pan_zoom`]) moves the photo's part of each slide's texture: the photo
//! inside its image cell for a composed slide, while the backdrop, margins, stroke and shadow stay
//! where they are. A photo drawn on its own, and a slide with overlays (drawn into its texture,
//! where they can cross the cell's edge), move as a whole. A title screen does not move.

use egui::{Align2, Color32, Pos2, Rect, pos2, vec2};
use lightcraft_catalog::PhotoId;
use lightcraft_engine::slideshow::{Item, Playback, Tick, Title};
use lightcraft_slideshow::View;
use lightcraft_workspace_runtime::slides::wanted;
use serde_json::{Value, json};

use crate::LightcraftApp;
use crate::icons::Icon;
use crate::render::Slot;
use crate::widgets::{icon_button, register};

/// Slides prepared ahead of the one up.
pub use lightcraft_workspace_runtime::slides::AHEAD;
/// Seconds the playback controls stay after the pointer last moved.
pub const CONTROLS_SECS: f64 = 2.5;

/// A running slideshow.
#[derive(Clone, Debug)]
pub struct Run {
    pub play: Playback,
    /// The playback controls show until this time (egui time).
    pub controls_until: f64,
    /// Where the pointer was last frame (the controls appear when it moves).
    pub pointer: Option<Pos2>,
    /// Slides no render can be made for (gone from the catalog, nothing to read): shown with
    /// whatever stand-in there is, never waited for.
    pub unrenderable: Vec<Item>,
}

/// `view.slideshow {interval?, seed?, slideDuration?, fadeDuration?, fadeColor?, randomOrder?,
/// repeat?, preparePreviews?, manual?, panAndZoom?, panAndZoomAmount?}`: play the photos in view
/// from the selected one with the library's playback settings; the keys given change them for
/// this run only (`interval` = slideDuration, `seed` fixes the random order and the pan and zoom
/// paths). The intro and ending screens that are on (`slideshow.titles`)
/// play before the first photo and after the last one. With no photos in view there is nothing
/// to show (titles alone don't make a slideshow).
pub fn start(app: &mut LightcraftApp, p: &Value, now: f64) -> Result<Value, String> {
    let (play, out) = app.begin_slides(p, now)?;
    app.ui.slideshow = Some(Box::new(Run { play, controls_until: 0.0, pointer: None, unrenderable: Vec::new() }));
    app.ui.fullscreen = true;
    app.ui.zoom = crate::state::Zoom::Fit;
    app.ui.tool.clear();
    Ok(out)
}

/// End the slideshow (back to the view it started from, on the last photo shown).
pub fn end(app: &mut LightcraftApp) {
    app.ui.slideshow = None;
    app.ui.fullscreen = false;
    app.renderer.release_slides(&[]);
}

/// The slideshow's own commands (the playback controls and their keys).
pub fn command(app: &mut LightcraftApp, id: &str, now: f64) -> Result<Value, String> {
    let Some(run) = app.ui.slideshow.as_mut() else { return Err("no slideshow is playing".into()) };
    let t = match id {
        "slideshow.togglePause" => {
            run.play.toggle_pause(now);
            return Ok(state(&run.play, now));
        }
        "slideshow.next" => run.play.step(1, now),
        "slideshow.previous" => run.play.step(-1, now),
        _ => {
            end(app);
            return Ok(Value::Null);
        }
    };
    after(app, t);
    Ok(app.ui.slideshow.as_ref().map(|r| state(&r.play, now)).unwrap_or(json!({"ended": true})))
}

pub use lightcraft_workspace_runtime::slides::state;

/// Act on what the timeline did: follow the slide with the selection, or end.
fn after(app: &mut LightcraftApp, t: Tick) {
    match t {
        Tick::Advanced(Item::Photo(id)) if app.active_photo_ref().is_none_or(|key| key.id != id.0) => {
            let _ = app.run("library.select", json!({"ids": [id.0]}));
        }
        Tick::Ended => end(app),
        _ => {}
    }
}

/// Can `item` be shown as a slide now: its texture exists (or it can't be rendered at all, and
/// its stand-in is all there will be: playback goes on rather than waiting forever).
pub fn ready(app: &LightcraftApp, item: Item) -> bool {
    app.slide_ready(item) || app.ui.slideshow.as_ref().is_some_and(|r| r.unrenderable.contains(&item))
}

/// Advance a running slideshow (every frame, before drawing).
pub fn tick(app: &mut LightcraftApp, ctx: &egui::Context, now: f64) {
    if app.ui.slideshow.is_none() {
        app.renderer.release_slides(&[]);
        return;
    };
    if !app.ui.fullscreen {
        end(app);
        return;
    }
    let Some(mut run) = app.ui.slideshow.take() else { return };
    let t = run.play.tick(now, |item| run.unrenderable.contains(&item) || ready(app, item));
    app.ui.slideshow = Some(run);
    after(app, t);
    let Some(run) = app.ui.slideshow.as_ref() else { return };
    let f = run.play.frame(now);
    // A slide's time, and so its pan and zoom, starts only once it is ready: until then the
    // next frame comes soon, for the render queue to take the slide and show it.
    let shown = ready(app, run.play.current());
    let moving = run.play.pan_zoom_moving(now) && shown;
    if f.from.is_some() || moving {
        ctx.request_repaint(); // a fade, and pan and zoom, draw every frame
    } else if !shown {
        ctx.request_repaint_after(std::time::Duration::from_millis(16));
    } else if !run.play.is_paused() && !run.play.settings().manual {
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(run.play.remaining(now).clamp(0.016, 120.0)));
    }
    if run.controls_until > now {
        ctx.request_repaint_after(std::time::Duration::from_secs_f64((run.controls_until - now).clamp(0.016, CONTROLS_SECS)));
    }
}

/// A composed slide's size in pixels: `area` at `ppp`, its long side at most the texture side
/// (and the composer's limit), at least 16 × 16.
pub fn slide_px(area: Rect, ppp: f32, texture_side: usize) -> (usize, usize) {
    let px = |v: f32| if v.is_finite() { (v * ppp).round().max(16.0) as usize } else { 16 };
    let (w, h) = (px(area.width()), px(area.height()));
    let cap = texture_side.clamp(16, lightcraft_slideshow::MAX_SIDE);
    let long = w.max(h);
    if long <= cap {
        return (w, h);
    }
    let k = cap as f64 / long as f64;
    (((w as f64 * k).round() as usize).max(16), ((h as f64 * k).round() as usize).max(16))
}

/// The texture to draw for slide `item`: its own render, else (a photo) the loupe's or a
/// thumbnail (a slide stepped to with ←/→ shows at once, sharp when its render lands). A title
/// screen has nothing to stand in for it: the black canvas shows until it lands.
fn texture(app: &LightcraftApp, item: Item, physical_bounds: [f32; 2]) -> Option<&crate::render::Tex> {
    let Item::Photo(id) = item else { return app.renderer.textures.get(&Slot::Slide(item)) };
    slide_texture(app, id).or_else(|| app.renderer.main_for_fit(id, physical_bounds)).or_else(|| app.renderer.thumb(id))
}

/// Photo `id`'s own slide render.
fn slide_texture(app: &LightcraftApp, id: PhotoId) -> Option<&crate::render::Tex> {
    app.renderer.textures.get(&Slot::Slide(Item::Photo(id))).filter(|t| t.photo == id)
}

/// The part of `item`'s texture `t` that pan and zoom moves, in texture coordinates (0–1): the
/// photo's visible part of a composed slide without overlays (its image cell), else all of it (a
/// photo drawn on its own, a plain slide or a stand-in, and a slide with overlays, which are
/// drawn into its texture and can cross the cell's edge: they move with the slide). The cell
/// comes from the current settings and the size of the photo's render the slide was composed
/// from, so a texture rendered with older settings (its new render still on the way) also moves
/// whole.
pub(crate) fn moving_part(app: &LightcraftApp, item: Item, t: &crate::render::Tex) -> Rect {
    let Item::Photo(id) = item else { return full_uv() };
    if !slide_texture(app, id).is_some_and(|s| std::ptr::eq(s, t)) || !app.renderer.is_current(Slot::Slide(item), t.key) {
        return full_uv();
    }
    let Some(uv) = app.slide_region(t) else { return full_uv() };
    if uv.is_positive() { uv.intersect(full_uv()) } else { full_uv() }
}

#[cfg(test)]
use lightcraft_workspace_ui::slides::outside;
use lightcraft_workspace_ui::slides::{self, full_uv};
pub fn show(app: &mut LightcraftApp, ui: &mut egui::Ui) {
    let canvas = ui.max_rect();
    app.canvas_rect = Some(canvas);
    // (`ui.pointer` positions are relative to it)
    app.image_rect = Some(canvas);
    let Some(run) = app.ui.slideshow.as_ref() else { return };
    let now = app.tick_now();
    let ppp = ui.ctx().pixels_per_point();
    let side = super::detail::texture_side(ui.ctx());
    let want = wanted(&run.play, now);
    let frame = run.play.frame(now);
    let pz = run.play.pan_zoom(now);
    app.prepare_slides(&want, canvas, ppp, side);
    let physical_bounds = [canvas.width() * ppp, canvas.height() * ppp];
    let layer = |item, view: Option<View>| {
        let t = texture(app, item, physical_bounds)?;
        Some(slides::Layer { texture: t.id(), rect: slides::fit(canvas, t.size), part: moving_part(app, item, t), window: view.map(|v| v.window()) })
    };
    slides::show(
        ui,
        canvas,
        layer(frame.current, pz.current),
        frame.from.and_then(|from| layer(from, pz.from)),
        frame.from.is_some(),
        frame.progress,
        frame.fade_color,
    );
    register(ui, "slideshow:canvas", canvas);
    controls(app, ui, canvas, now);
}

/// The playback controls: previous, play / pause, next, slide n of N, end. They appear when the
/// pointer moves and fade out [`CONTROLS_SECS`] after it stops (or stay while it is over them).
fn controls(app: &mut LightcraftApp, ui: &mut egui::Ui, canvas: Rect, now: f64) {
    let t = crate::theme::Tokens::get(ui.ctx());
    let pos = ui.input(|i| i.pointer.latest_pos());
    let pressed = ui.input(|i| i.pointer.any_pressed());
    let bar = Rect::from_center_size(pos2(canvas.center().x, canvas.bottom() - 56.0), vec2(300.0, 44.0));
    let Some(run) = app.ui.slideshow.as_mut() else { return };
    let moved = pos.is_some() && run.pointer.is_some() && pos != run.pointer;
    let over = pos.is_some_and(|p| bar.expand(8.0).contains(p));
    if moved || pressed || (over && run.controls_until > now) {
        run.controls_until = now + CONTROLS_SECS;
    }
    run.pointer = pos.or(run.pointer);
    let left = run.controls_until - now;
    if left <= 0.0 {
        return;
    }
    let paused = run.play.is_paused();
    let (n, of) = run.play.position();
    let title = run.play.title();
    // fade out over the last half second
    let alpha = (left / 0.5).clamp(0.0, 1.0) as f32;
    let p = ui.painter_at(canvas);
    p.rect_filled(bar, 10.0, Color32::from_black_alpha((200.0 * alpha) as u8));
    let mut child =
        ui.new_child(egui::UiBuilder::new().max_rect(bar.shrink2(vec2(10.0, 4.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
    child.set_opacity(alpha);
    child.spacing_mut().item_spacing.x = 4.0;
    let size = vec2(36.0, 36.0);
    let mut fire = None;
    if icon_button(&mut child, "slideshowPrevious", Icon::ChevronLeft, size, false, true, "Previous slide (←)").clicked() {
        fire = Some("slideshow.previous");
    }
    let (icon, tip) = if paused { (Icon::Play, "Play (Space)") } else { (Icon::Pause, "Pause (Space)") };
    if icon_button(&mut child, "slideshowPlayPause", icon, size, false, true, tip).clicked() {
        fire = Some("slideshow.togglePause");
    }
    if icon_button(&mut child, "slideshowNext", Icon::ChevronRight, size, false, true, "Next slide (→)").clicked() {
        fire = Some("slideshow.next");
    }
    let (r, _) = child.allocate_exact_size(vec2(118.0, 36.0), egui::Sense::hover());
    let label = match title {
        Some(Title::Intro) => crate::i18n::tr("Intro").to_string(),
        Some(Title::Ending) => crate::i18n::tr("End").to_string(),
        None => format!("{n} / {of}"),
    };
    child.painter().text(r.center(), Align2::CENTER_CENTER, label, t.font(13.0), Color32::from_gray(230).gamma_multiply(alpha));
    if icon_button(&mut child, "slideshowEnd", Icon::Close, size, false, true, "End slideshow (Esc)").clicked() {
        fire = Some("slideshow.end");
    }
    if let Some(id) = fire {
        let _ = app.run(id, json!({}));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crossfade_bands_cover_the_old_slide_outside_the_new_one() {
        let outer = Rect::from_min_max(pos2(0.0, 0.0), pos2(100.0, 60.0));
        let inner = Rect::from_min_max(pos2(30.0, 0.0), pos2(70.0, 60.0));
        let bands = outside(outer, inner);
        let area: f32 = bands.iter().map(|b| b.area()).sum();
        assert_eq!(area, 100.0 * 60.0 - 40.0 * 60.0);
        assert_eq!(outside(outer, Rect::from_min_max(pos2(200.0, 0.0), pos2(300.0, 10.0))), vec![outer], "no overlap: all of it");
        assert!(outside(outer, outer.expand(5.0)).is_empty(), "covered");
    }
}
