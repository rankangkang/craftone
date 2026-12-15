//! Craftone support links. Only the explicitly labelled upstream link leaves the fork.
pub const GITHUB: &str = "https://github.com/rankangkang/lightcraft";
pub const UPSTREAM: &str = "https://github.com/storytold/lightcraft";
pub const APP_PAGE: &str = "https://github.com/rankangkang/lightcraft/releases";
pub const ISSUES: &str = "https://github.com/rankangkang/lightcraft/issues";
pub const HELP: &str = "https://github.com/rankangkang/lightcraft/tree/HEAD/docs";

pub const LINKS: &[(&str, &str, &str)] = &[
    ("app.help", "Craftone Help", HELP),
    ("app.discord", "Craftone issues…", ISSUES),
    ("app.website", "Craftone Website", APP_PAGE),
    ("app.github", "Craftone on GitHub", GITHUB),
    ("app.artcraft", "LightCraft upstream", UPSTREAM),
    ("app.feedback", "Send Feedback…", FEEDBACK),
];

/// Where feedback and bug reports go.
pub const FEEDBACK: &str = "https://github.com/rankangkang/lightcraft/issues/new";

/// The URL behind a link command id.
pub fn url_of(cmd: &str) -> Option<&'static str> {
    LINKS.iter().find(|(id, _, _)| *id == cmd).map(|(_, _, u)| *u)
}

/// Open `url` in the user's browser (through the host's `open_url` service).
pub fn open(app: &mut crate::LightcraftApp, url: &str) -> Result<serde_json::Value, String> {
    let open = app.services.open_url.as_mut().ok_or("can't open links here")?;
    open(url)?;
    Ok(serde_json::json!({ "url": url }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_are_https_and_name_this_app() {
        for (id, label, url) in LINKS {
            assert!(url.starts_with("https://"), "{id}");
            assert!(!label.is_empty());
            assert_eq!(url_of(id), Some(*url));
        }
        assert_eq!(APP_PAGE, format!("{GITHUB}/releases"));
        assert_ne!(GITHUB, UPSTREAM);
        assert_eq!(FEEDBACK, format!("{GITHUB}/issues/new"));
    }
}
