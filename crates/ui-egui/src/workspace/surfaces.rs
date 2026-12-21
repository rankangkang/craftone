//! Temporary integration with the original SDK and texture table. All requests
//! resolve against the same live library as the main grid.
use crate::{LightcraftApp, render::Slot};
use lightcraft_workspace_api::{
    PhotoRef,
    people::{Bounds, NameFaces, Person, PersonPage, Unnamed},
};
use lightcraft_workspace_runtime::{people, slides};
use std::sync::Arc;
impl LightcraftApp {
    pub(crate) fn named_people(&mut self) -> Arc<[Person]> {
        let (runtime, caches) = self.split_runtime_caches();
        caches.people.rows(runtime.session())
    }
    pub(crate) fn people_filters(&self) -> (Option<String>, Vec<lightcraft_engine::FilterChip>) {
        let session = self.runtime().session();
        (session.filter.person.clone(), lightcraft_engine::filter_chips(&session.filter, &session.catalog))
    }
    pub(crate) fn known_names(&mut self) -> Arc<Vec<String>> {
        let (runtime, caches) = self.split_runtime_caches();
        caches.person_names(&runtime.session().catalog)
    }
    pub(crate) fn portrait_texture(&mut self, person: &Person, edge: usize) -> Option<egui::TextureId> {
        let (runtime, renderer) = self.split_runtime_renderer();
        let job = people::portrait(runtime.session_mut(), person, edge)?;
        renderer.variant(job).map(|t| t.id())
    }
    pub(crate) fn face_texture(&mut self, photo: u64, bounds: Bounds, edge: usize) -> Option<egui::TextureId> {
        let (runtime, renderer) = self.split_runtime_renderer();
        let job = people::crop(runtime.session_mut(), photo, bounds, edge)?;
        renderer.variant(job).map(|t| t.id())
    }
    pub(crate) fn name_faces(&mut self, name: &str, regions: &[(u64, usize)]) -> Result<(), String> {
        let library = self.runtime().library_generation();
        let params = people::name_faces(self.runtime().session(), NameFaces { library, name, regions })?;
        self.run("faces.nameFaces", params).map(|_| ())
    }
    pub(crate) fn current_person_page(&self, name: &str) -> Option<Arc<PersonPage>> {
        let current_revision = self.runtime().session().catalog.revision;
        let (shown, revision, _, _, page) = self.caches.person_page.as_ref()?;
        (shown == name && *revision == current_revision).then(|| page.clone())
    }

    pub(crate) fn person_details(&mut self, name: &str, now: f64) -> Arc<PersonPage> {
        let (rev, indexed) = {
            let session = self.runtime().session();
            (session.catalog.revision, session.face_index_generation())
        };
        if let Some((n, r, i, at, page)) = &self.caches.person_page
            && n == name
            && *r == rev
            && !page.updating
            && ((*i == indexed && page.pending == 0) || now - *at < 1.0)
        {
            return page.clone();
        }
        let previous = self.caches.person_page.as_ref().filter(|(n, r, i, _, page)| n == name && *r == rev && (page.updating || *i == indexed));
        let retained = previous.map(|(_, _, i, _, page)| (*i, page.clone()));
        let mut page = people::page(self.runtime_mut().session_mut(), name, Some(4), retained.is_some());
        let confirmed_indexed = if let Some((i, previous)) = retained {
            page.name = previous.name.clone();
            page.total = previous.total;
            page.confirmed = previous.confirmed.clone();
            i
        } else {
            indexed
        };
        let page = Arc::new(page);
        self.caches.person_page = Some((name.to_string(), rev, confirmed_indexed, now, page.clone()));
        page
    }
    pub(crate) fn unknown_faces(&mut self, now: f64) -> Arc<Unnamed> {
        let rev = self.runtime().session().catalog.revision;
        let indexed = self.caches.faces_indexed;
        if let Some((r, i, at, list)) = &self.caches.unnamed
            && *r == rev
            && (*i == indexed || now - *at < 3.0)
        {
            return list.clone();
        }
        let list = Arc::new(people::unknown(self.runtime_mut().session_mut()));
        // what was selected and has since been named (or removed) is no longer selected
        let present: std::collections::HashSet<(u64, usize)> = list.faces.iter().map(|f| (f.photo, f.index)).collect();
        self.ui.unnamed_selected.retain(|k| present.contains(k));
        self.caches.unnamed = Some((rev, indexed, now, list.clone()));
        list
    }
    pub(crate) fn secondary_texture(&mut self, photo: PhotoRef, size: [usize; 2], physical: [f32; 2]) -> Option<(egui::TextureId, [usize; 2])> {
        let id = lightcraft_catalog::PhotoId(photo.id);
        let job = {
            let (runtime, renderer) = self.split_runtime_renderer();
            slides::second(runtime.session_mut(), photo, size).map(|j| renderer.job_for(Slot::Second, j))
        };
        if let Some(job) = job
            && self.renderer.textures.get(&Slot::Second).is_none_or(|t| t.key != job.key)
            && !self.renderer.is_pending(Slot::Second)
        {
            self.renderer.request(Slot::Second, job, 95);
        }
        let mine = |s: Slot| self.renderer.textures.get(&s).filter(|t| t.photo == id);
        // Main can be explicitly zoomed while this automatic Fit view is open. Do not borrow
        // its nearest sampler: use the smooth thumbnail until this window's render is ready.
        let tex = mine(Slot::Second).or_else(|| self.renderer.main_for_fit(id, physical)).or_else(|| self.renderer.thumb(id));
        tex.map(|t| (t.id(), t.size))
    }
}

use crate::panels::slideshow::slide_px;
use egui::{Rect, pos2};
use lightcraft_catalog::PhotoId;
use lightcraft_engine::slideshow::{Item, Playback};
use serde_json::{Value, json};

impl LightcraftApp {
    pub(crate) fn begin_slides(&mut self, p: &Value, now: f64) -> Result<(Playback, Value), String> {
        let (play, first, out) = slides::start(self.runtime_mut().session_mut(), p, now)?;
        if let Some(first) = first {
            let _ = self.run("library.select", json!({"ids":[first.0]}));
        }
        let _ = self.runtime_mut().session_mut().end_interaction();
        Ok((play, out))
    }
    pub(crate) fn slide_ready(&self, item: Item) -> bool {
        let slot = Slot::Slide(item);
        self.renderer.failure(slot).is_some()
            || match item {
                Item::Photo(id) => {
                    self.renderer.textures.get(&slot).is_some_and(|t| t.photo == id) || self.runtime().session().catalog.photo(id).is_none()
                }
                Item::Title(_) => self.renderer.textures.contains_key(&slot),
            }
    }
    pub(crate) fn slide_region(&self, t: &crate::render::Tex) -> Option<Rect> {
        let session = self.runtime().session();
        if session.slides_plain() || session.slide_overlays.any() {
            return None;
        }
        let [w, h] = t.size;
        let [pw, ph] = t.slide_photo.filter(|[pw, ph]| w > 0 && h > 0 && *pw > 0 && *ph > 0)?;
        let v = lightcraft_slideshow::layout(&session.slide_layout, pw as f64 / ph as f64, w, h).visible;
        let (w, h) = (w as f64, h as f64);
        Some(Rect::from_min_max(pos2((v.x0 / w) as f32, (v.y0 / h) as f32), pos2((v.x1 / w) as f32, (v.y1 / h) as f32)))
    }
    pub(crate) fn prepare_slides(&mut self, want: &[(Item, u32)], canvas: Rect, ppp: f32, side: usize) {
        let mut unrenderable = Vec::new();
        for (item, priority) in want {
            match *item {
                Item::Title(t) => {
                    let (w, h) = slide_px(canvas, ppp, side);
                    let compose = self.runtime().session().title_compose(t, w, h);
                    self.renderer.request_title(Slot::Slide(*item), compose, *priority);
                }
                Item::Photo(id) => match self.slide_job(id, canvas, ppp, side) {
                    Some(job) => self.renderer.request(Slot::Slide(*item), job, *priority),
                    None => unrenderable.push(*item),
                },
            }
        }
        if let Some(run) = self.ui.slideshow.as_mut() {
            for id in unrenderable {
                if !run.unrenderable.contains(&id) {
                    run.unrenderable.push(id);
                }
            }
        }
        let keep: Vec<Item> = want.iter().map(|(id, _)| *id).collect();
        self.renderer.release_slides(&keep);
    }
    /// The render that shows slide `id` in `area` (logical points at `ppp`). The one place that
    /// decides what a slide's picture is:
    /// - with the plain layout (no margins, border, shadow or backdrop: [`SlideSettings::is_plain`])
    ///   the photo as developed, fitted to the screen (drawn over black);
    /// - otherwise the slide composed with the library's layout (`slideshow.layout`) at the screen's
    ///   pixels: the photo rendered at its image cell's size, then composed on the render worker, so
    ///   a slide is ready (and fades) like any other texture.
    ///
    /// [`SlideSettings::is_plain`]: lightcraft_engine::slide::SlideSettings::is_plain
    fn slide_job(&mut self, id: PhotoId, area: Rect, ppp: f32, texture_side: usize) -> Option<lightcraft_engine::RenderJob> {
        let (native, aspect, plain) = slides::picture(self.runtime().session(), id)?;
        if !plain {
            let (w, h) = slide_px(area, ppp, texture_side);
            let edge = self.ui.settings.loupe_edge(w.max(h) as f32, native, texture_side);
            return self.runtime_mut().session_mut().slide_job(id, w, h, Some(edge));
        }
        let fit = (area.width() / aspect).min(area.height());
        let drawn_long = fit.max(fit * aspect) * ppp;
        let edge = self.ui.settings.loupe_edge(drawn_long, native, texture_side);
        let (w, h) = if aspect >= 1.0 { (edge, (edge as f32 / aspect) as usize) } else { ((edge as f32 * aspect) as usize, edge) };
        self.runtime_mut().session_mut().loupe_job(id, w.max(8), h.max(8), true)
    }
}

impl LightcraftApp {
    pub(crate) fn print_templates(&mut self) -> Arc<lightcraft_workspace_api::printing::Templates> {
        let (runtime, caches) = self.split_runtime_caches();
        caches.print_templates.read(runtime.session())
    }
}

impl LightcraftApp {
    pub(crate) fn import_presets(&mut self) -> Arc<lightcraft_workspace_api::saved::PresetMenu> {
        let (runtime, caches) = self.split_runtime_caches();
        caches.import_presets.read(runtime.session())
    }
}

impl crate::LightcraftApp {
    pub(crate) fn print_view(&mut self, page: usize) -> lightcraft_workspace_api::printing::View {
        let (runtime, caches) = self.split_runtime_caches();
        lightcraft_workspace_runtime::print_view::view(runtime.session(), &mut caches.print_view, page)
    }
    pub(crate) fn print_image(
        &mut self,
        q: &lightcraft_workspace_api::printing::ImageQuery,
        live: bool,
    ) -> (Option<lightcraft_workspace_api::printing::Image>, Option<egui::TextureId>) {
        let image = {
            let (runtime, caches) = self.split_runtime_caches();
            lightcraft_workspace_runtime::print_view::image(runtime.session(), &mut caches.print_view, q)
        };
        let texture = if let (Some(p), Some(image)) = (q.photo, image.as_ref()) {
            let id = lightcraft_catalog::PhotoId(p.id);
            if live {
                let px = self.renderer.thumb_bucket(id).unwrap_or_else(|| (image.size[0].max(image.size[1]) * 2.0).clamp(64.0, 1024.0) as usize);
                crate::panels::grid::request_thumb(self, id, px, 10);
            }
            self.renderer.thumb(id).map(|t| t.id())
        } else {
            None
        };
        (image, texture)
    }
    pub(crate) fn print_operation(
        &mut self,
        r: lightcraft_workspace_api::printing::Request,
    ) -> Result<lightcraft_workspace_api::printing::ResultInfo, String> {
        let (id, params) = {
            let (runtime, caches) = self.split_runtime_caches();
            lightcraft_workspace_runtime::print_view::command(runtime.session(), &mut caches.print_view, &r)?
        };
        self.run(id, params).map(|v| lightcraft_workspace_runtime::print_view::result(&v))
    }
    pub(crate) fn print_browser(
        &mut self,
        key: lightcraft_workspace_api::printing::Key,
        action: lightcraft_workspace_api::printing::TemplateIntent,
        path: Option<&str>,
    ) -> Result<lightcraft_workspace_api::printing::TemplateResult, String> {
        {
            let (runtime, caches) = self.split_runtime_caches();
            caches.print_view.check(runtime.session(), key)?;
        }
        let request = lightcraft_workspace_api::printing::TemplateRequest { library: key.library, action };
        let (id, params) = lightcraft_workspace_runtime::printing::browser_command(self.runtime().session(), &request, path)?;
        self.run(id, params).map(|v| lightcraft_workspace_runtime::printing::browser_result(&v))
    }
}
