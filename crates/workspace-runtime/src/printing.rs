//! The preview keeps just one page, even for a selection larger than
//! the print limit. The output job still validates and composes all pages.
use lightcraft_engine::{
    Session,
    catalog::PhotoId,
    export::ExportOptions,
    print::{
        MAX_JOB_PAGES, compose,
        layout::{Layout, Rect},
        template::PrintSettings,
    },
};
use lightcraft_workspace_api::printing::Image;

fn targets(s: &Session) -> &[PhotoId] {
    if s.selection.ids.is_empty() { s.selection.active.as_slice() } else { &s.selection.ids }
}
pub fn count(s: &Session) -> usize {
    targets(s).len()
}
pub fn first(s: &Session) -> Option<PhotoId> {
    targets(s).first().copied()
}
pub fn grid(s: &Session, layout: &Layout, page: usize) -> Vec<(Rect, Option<PhotoId>)> {
    let ids = targets(s);
    let rects = layout.grid_rects().unwrap_or_default();
    let offset = page.saturating_mul(rects.len());
    if ids.len() > compose::MAX_PHOTOS || layout.page_count(ids.len()) > MAX_JOB_PAGES || offset >= ids.len() {
        return rects.into_iter().map(|r| (r, None)).collect();
    }
    rects.into_iter().zip(ids[offset..].iter().copied().map(Some)).collect()
}

pub fn image(s: &Session, st: &PrintSettings, photo: Option<PhotoId>, size: [f32; 2]) -> Option<Image> {
    let im = &st.image;
    // the photo's shape: its cropped size, or 3:2 for a placeholder
    let (nw, nh) = photo.and_then(|id| s.catalog.photo(id)).map_or((3.0, 2.0), |p| {
        let (w, h) = lightcraft_engine::export::output_size(p, &ExportOptions::default());
        (w as f64, h as f64)
    });
    let scale = 8.0; // sub-point resolution for the rounding in `place`
    let aw = (f64::from(size[0]) * scale).round() as usize;
    let ah = (f64::from(size[1]) * scale).round() as usize;
    let p = compose::place(nw, nh, aw, ah, im.zoom_to_fill, im.rotate_to_fit)?;

    Some(Image { size: [p.w as f32 / scale as f32, p.h as f32 / scale as f32], rotated: p.rotated })
}

use lightcraft_workspace_api::printing::{Folder, Template, TemplateAction, Templates};
use serde_json::{Value, json};
use std::sync::Arc;

#[derive(Default)]
pub struct TemplateCache(Option<Arc<Templates>>);
impl TemplateCache {
    /// Called after the registered command, before another view can query.
    pub fn changed(&mut self, id: &str) {
        if id.starts_with("print.template.") || matches!(id, "edit.undo" | "edit.redo") {
            self.0 = None;
        }
    }
    pub fn read(&mut self, s: &Session) -> Arc<Templates> {
        if let Some(view) = &self.0
            && view.library == s.library_generation()
        {
            return view.clone();
        }
        let folders: Vec<_> = std::iter::once(None).chain(s.print_template_folders.iter().cloned().map(Some)).collect();
        let mut rows = (0..folders.len()).map(|_| Vec::new()).collect::<Vec<_>>();
        let lookup: std::collections::HashMap<_, _> = folders.iter().enumerate().map(|(i, n)| (n.as_deref(), i)).collect();
        for (index, t) in s.print_templates.iter().enumerate() {
            if let Some(group) = lookup.get(&t.folder.as_deref()).and_then(|i| rows.get_mut(*i)) {
                group.push(Template { index, name: t.name.clone() });
            }
        }
        let view = Arc::new(Templates { library: s.library_generation(), folders, rows });
        self.0 = Some(view.clone());
        view
    }
}
pub fn template_command(s: &Session, library: u64, action: TemplateAction<'_>) -> Result<(&'static str, Value), String> {
    if s.library_generation() != library {
        return Err("The library changed before the template operation".into());
    }
    let folder = |f: Option<&str>| f.unwrap_or(lightcraft_engine::print::template::DEFAULT_FOLDER).to_owned();
    Ok(match action {
        TemplateAction::Save { name, folder: f } => {
            let mut params = json!({"name":name});
            match f {
                Folder::Keep => {}
                Folder::User => params["folder"] = json!(folder(None)),
                Folder::Named(n) => params["folder"] = json!(n),
            };
            ("print.template.save", params)
        }
        TemplateAction::Apply(name) => ("print.template.apply", json!({"name":name})),
        TemplateAction::Delete(name) => ("print.template.delete", json!({"name":name})),
        TemplateAction::Move { name, folder: f } => ("print.template.move", json!({"name":name,"folder":folder(f)})),
        TemplateAction::Import { path, folder: f } => ("print.template.import", json!({"path":path,"folder":folder(f)})),
        TemplateAction::Export { name, path } => ("print.template.export", json!({"name":name,"path":path})),
        TemplateAction::CreateFolder(name) => ("print.template.folder.create", json!({"name":name})),
        TemplateAction::RenameFolder { from, to } => ("print.template.folder.rename", json!({"name":from,"to":to})),
        TemplateAction::DeleteFolder(name) => ("print.template.folder.delete", json!({"name":name})),
    })
}
pub fn template_file(name: &str) -> String {
    let stem = lightcraft_engine::slide_template::file_stem(name).unwrap_or_else(|| "Print Template".into());
    format!("{stem}.{}", lightcraft_engine::print::template::FILE_EXT)
}

pub fn browser_command(
    s: &Session,
    request: &lightcraft_workspace_api::printing::TemplateRequest,
    path: Option<&str>,
) -> Result<crate::edit::Command, String> {
    use lightcraft_workspace_api::printing::TemplateIntent as I;
    let action = match &request.action {
        I::Save { name, folder } => TemplateAction::Save {
            name,
            folder: match folder {
                None => Folder::Keep,
                Some(None) => Folder::User,
                Some(Some(n)) => Folder::Named(n),
            },
        },
        I::Apply(n) => TemplateAction::Apply(n),
        I::Delete(n) => TemplateAction::Delete(n),
        I::Move { name, folder } => TemplateAction::Move { name, folder: folder.as_deref() },
        I::Import { folder } => TemplateAction::Import { path: path.ok_or("Choose a template file to import")?, folder: folder.as_deref() },
        I::Export { name } => TemplateAction::Export { name, path: path.ok_or("Choose a path to export the template")? },
        I::CreateFolder(n) => TemplateAction::CreateFolder(n),
        I::RenameFolder { from, to } => TemplateAction::RenameFolder { from, to },
        I::DeleteFolder(n) => TemplateAction::DeleteFolder(n),
    };
    template_command(s, request.library, action)
}
pub fn browser_result(result: &Value) -> lightcraft_workspace_api::printing::TemplateResult {
    lightcraft_workspace_api::printing::TemplateResult {
        name: result["name"].as_str().map(str::to_owned),
        path: result["path"].as_str().map(str::to_owned),
        moved: result["moved"] == true,
    }
}
