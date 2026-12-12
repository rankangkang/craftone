//! Render one selection to independent output specifications in the same grid order.
//! All recipes and targets are checked before the first write. Only one variant
//! runs at a time, sharing the usual export memory gate and placement rules.
use super::{Destination, ExportFormat, ExportOptions, OutputSpace, PreparedExport, prepare_batch, run_batch};
use crate::Session;
use lightcraft_catalog::PhotoId;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{collections::HashSet, path::Path};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub struct Variant {
    pub subfolder: String,
    pub format: ExportFormat,
    pub color_space: OutputSpace,
    pub long_edge: u32,
    pub quality: u8,
    pub remove_location: bool,
    pub naming: String,
}

impl Default for Variant {
    fn default() -> Self {
        Self {
            subfolder: String::new(),
            format: ExportFormat::Jpeg,
            color_space: OutputSpace::Srgb,
            long_edge: 0,
            quality: 90,
            remove_location: false,
            naming: "{name}".into(),
        }
    }
}

impl Variant {
    pub fn defaults() -> Vec<Self> {
        vec![
            Self { subfolder: "Small".into(), long_edge: 1600, remove_location: true, ..Self::default() },
            Self { subfolder: "Full".into(), format: ExportFormat::Tiff, ..Self::default() },
        ]
    }
    fn options(&self) -> Result<ExportOptions, String> {
        if !matches!(self.format, ExportFormat::Jpeg | ExportFormat::Tiff | ExportFormat::Png) {
            return Err("Choose JPEG, PNG or TIFF for each output".into());
        }
        if self.subfolder.is_empty()
            || self.subfolder.contains(['{', '}'])
            || super::clean_album_name(&self.subfolder) != self.subfolder
            || super::clean_subfolder(&self.subfolder) != self.subfolder
            || self.subfolder.contains('/')
        {
            return Err("Give each output a single, valid subfolder name".into());
        }
        let params = json!(self);
        let opts = ExportOptions::from_params(&params).map_err(|e| e.to_string())?;
        if opts.effective_space() != self.color_space {
            return Err("This format cannot preserve the requested color space".into());
        }
        Ok(opts)
    }
}

pub fn validate_variants(variants: &[Variant]) -> Result<Vec<ExportOptions>, String> {
    if variants.is_empty() {
        return Err("Add at least one output".into());
    }
    let mut names = HashSet::new();
    variants
        .iter()
        .map(|variant| {
            if !names.insert(variant.subfolder.to_lowercase()) {
                return Err("Each output needs a different subfolder".into());
            }
            variant.options()
        })
        .collect()
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct VariantSet {
    pub name: String,
    pub variants: Vec<Variant>,
}

pub struct MultiBatch {
    destination: Destination,
    groups: Vec<(ExportOptions, Vec<PreparedExport>)>,
    pub total: usize,
}

impl MultiBatch {
    pub fn prepare(s: &mut Session, params: &Value) -> Result<Self, String> {
        let obj = params.as_object().ok_or("Expected export options")?;
        if let Some(k) = obj.keys().find(|k| !matches!(k.as_str(), "dir" | "variants" | "variantSet" | "ids" | "id" | "background")) {
            return Err(format!("Unexpected multi-output option {k}"));
        }
        if params.get("background").is_some_and(|b| !b.is_boolean()) {
            return Err("Expected a boolean background option".into());
        }
        let dir = params.get("dir").and_then(Value::as_str).filter(|d| !d.trim().is_empty()).ok_or("Choose an output folder")?.to_owned();
        let specs: Vec<Variant> = match (params.get("variants"), params.get("variantSet")) {
            (Some(v), None) => serde_json::from_value(v.clone()).map_err(|e| e.to_string())?,
            (None, Some(Value::String(name))) => {
                s.export_sets.iter().find(|set| set.name.eq_ignore_ascii_case(name.trim())).ok_or("Unknown output set")?.variants.clone()
            }
            _ => return Err("Provide either variants or one named output set".into()),
        };
        let opts = validate_variants(&specs)?;
        let mut ids = s.targets(params).map_err(|e| e.to_string())?;
        if ids.is_empty() {
            return Err("Select photos to export".into());
        }
        let mut wanted: HashSet<_> = ids.iter().copied().collect();
        if wanted.len() != ids.len() {
            return Err("Duplicate export photo".into());
        }
        if !obj.contains_key("ids") && !obj.contains_key("id") {
            let mut ordered: Vec<_> = s.visible().iter().copied().filter(|id| wanted.remove(id)).collect();
            ordered.extend(ids.iter().copied().filter(|id| wanted.contains(id)));
            ids = ordered;
        }
        let total = ids.len().checked_mul(opts.len()).ok_or("Too many outputs")?;
        let mut groups = Vec::new();
        for opt in opts {
            check_folder(&dir, &opt.subfolder)?;
            let items = prepare_batch(s, &ids, &opt)?;
            groups.push((opt, items));
        }
        Ok(Self { destination: Destination { dir, exact: None }, groups, total })
    }

    pub fn run(
        self,
        write: &mut dyn FnMut(&str, &[u8]) -> Result<(), String>,
        progress: &mut dyn FnMut(usize, usize, &str) -> bool,
    ) -> Result<Value, String> {
        let mut files = Vec::new();
        let mut cancelled = false;
        for (i, (opt, items)) in self.groups.into_iter().enumerate() {
            let photos: Vec<PhotoId> = items.iter().map(|item| item.photo).collect();
            let offset = files.len();
            let mut guarded = |path: &str, bytes: &[u8]| {
                check_folder(&self.destination.dir, &opt.subfolder)?;
                write(path, bytes)
            };
            let results = run_batch(items, &opt, &self.destination, &mut guarded, &|path| Path::new(path).exists(), false, &mut |index, name| {
                cancelled = !progress(offset + index, self.total, name);
                !cancelled
            })?;
            for (photo, mut result) in photos.into_iter().zip(results) {
                result["variant"] = json!(i);
                result["subfolder"] = json!(opt.subfolder);
                result["photo"] = json!(photo);
                result["colorSpace"] = json!(opt.effective_space());
                files.push(result);
            }
            if cancelled {
                break;
            }
        }
        let failed = files.iter().filter(|f| f.get("error").is_some()).count();
        Ok(json!({"total":self.total,"written":files.len()-failed,"failed":failed,"cancelled":cancelled,"files":files}))
    }
}

fn check_folder(dir: &str, folder: &str) -> Result<(), String> {
    let path = Path::new(dir).join(folder);
    match std::fs::symlink_metadata(path) {
        Ok(m) if !m.is_dir() => Err(format!("{folder} is not a regular output directory")),
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
        _ => Ok(()),
    }
}
