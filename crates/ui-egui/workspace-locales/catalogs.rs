//! Apply the fork's display vocabulary only to built-in translations. Keep
//! upstream catalogs, user text, paths and historic release commands intact.
use std::{collections::BTreeMap, fs, path::Path};
type Messages = BTreeMap<String, String>;
type Error = Box<dyn std::error::Error>;

fn load(path: &Path) -> Result<Messages, Error> {
    Ok(serde_json::from_str(&fs::read_to_string(path)?).map_err(|e| format!("{}: {e}", path.display()))?)
}

fn display(text: &str, cli_help: bool) -> String {
    let text = text.replace("LightCraft", "Craftone").replace("CraftoneData", "LightCraftData");
    if cli_help { text.replace("lightcraft-cli", "craftone-cli") } else { text }
}

pub fn prepare(out: &Path) -> Result<(), Error> {
    let overlays = Path::new("workspace-locales");
    let common = load(&overlays.join("common.json"))?;
    for entry in fs::read_dir("locales")? {
        let path = entry?.path();
        if path.extension().is_none_or(|ext| ext != "json") {
            continue;
        }
        let name = path.file_name().and_then(|n| n.to_str()).ok_or("invalid catalog filename")?;
        let mut result = Messages::new();
        for (key, value) in load(&path)? {
            if matches!(
                key.as_str(),
                "ArtCraft Website"
                    | "ArtCraft — more creative apps"
                    | "Join the ArtCraft Discord"
                    | "Join the ArtCraft Discord…"
                    | "Join the ArtCraft community on Discord"
            ) {
                continue;
            }
            let cli = key.starts_with("Start the app with --control");
            if result.insert(display(&key, cli), display(&value, cli)).is_some() {
                return Err(format!("{name}: ambiguous product translation for {key:?}").into());
            }
        }
        if !name.ends_with("-formats.json") {
            for (key, value) in &common {
                result.entry(key.clone()).or_insert_with(|| value.clone());
            }
        }
        let overlay = overlays.join(name);
        if overlay.try_exists()? {
            result.extend(load(&overlay)?);
        }
        fs::write(out.join(name), serde_json::to_vec(&result)?)?;
    }
    Ok(())
}
