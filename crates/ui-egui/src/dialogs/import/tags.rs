//! Product translations and engine template queries for the independent editor.
use lightcraft_workspace_ui::{labels::Labels, template as view};
use std::sync::Arc;
pub(crate) fn labels(ctx: &egui::Context) -> Arc<Labels> {
    type Cached = (crate::i18n::Locale, Arc<Labels>);
    let language = crate::i18n::language();
    let key = egui::Id::unique("workspace-import-labels");
    if let Some((_, labels)) = ctx.data(|d| d.get_temp::<Cached>(key)).filter(|(old, _)| *old == language) {
        return labels;
    }
    let help = lightcraft_workspace_runtime::intake::template_help();
    let keys = view::KEYS
        .iter()
        .copied()
        .chain(lightcraft_workspace_ui::import::KEYS.iter().copied())
        .chain(lightcraft_workspace_ui::template_browser::KEYS.iter().copied())
        .chain(help.tokens.iter().map(|t| t.meaning))
        .chain(lightcraft_workspace_runtime::intake::recipe_controls().iter().map(|s| s.label))
        .chain(help.directives.iter().map(|(_, m)| *m))
        .chain(help.notes.iter().copied())
        .chain(["Choose an album…", "Albums", "Search albums", "No albums yet", "No albums match", "Cut", "Copy", "Paste", "Select All"]);
    // Formatted messages are stored separately from plain words in the product catalogs.
    // Resolve them through the existing generated formatter, retaining only argument markers for the view.
    let formats = [
        ("Example: {example}", crate::i18n::tr_format!("Example: {example}", example = "{example}")),
        ("Backup: {example}", crate::i18n::tr_format!("Backup: {example}", example = "{example}")),
        ("Adjustments: {n}", crate::i18n::tr_format!("Adjustments: {n}", n = "{n}")),
        (
            "Unknown tag{s} {} stay{} as typed (see Tags)",
            crate::i18n::tr_format!("Unknown tag{s} {} stay{} as typed (see Tags)", "{0}", "{1}", s = "{s}"),
        ),
        ("Insert at the cursor (also written {})", crate::i18n::tr_format!("Insert at the cursor (also written {})", "{0}")),
        ("{{date:…}} directives: {}", crate::i18n::tr_format!("{{date:…}} directives: {}", "{0}")),
        ("Delete “{name}”?", crate::i18n::tr_format!("Delete “{name}”?", name = "{name}")),
    ];
    let labels = Arc::new(Labels::new(keys.map(|key| (key, crate::i18n::tr(key).to_owned())).chain(formats)));
    ctx.data_mut(|d| d.insert_temp(key, (language, Arc::clone(&labels))));
    labels
}
pub(crate) fn unknown_tags_warning(ui: &mut egui::Ui, template: &str) {
    let l = labels(ui.ctx());
    view::unknown_tags_warning(ui, &lightcraft_workspace_runtime::intake::unknown_tokens(template), &l)
}
pub(crate) use view::{insert_at_cursor, template_field};
pub(crate) fn tag_help(ui: &mut egui::Ui, key: &str, text: &mut String, id: egui::Id) {
    let l = labels(ui.ctx());
    view::tag_help(ui, key, text, id, lightcraft_workspace_runtime::intake::template_help(), &l)
}

#[cfg(test)]
pub(crate) fn tag_toggle(ui: &mut egui::Ui, key: &str) -> bool {
    let l = labels(ui.ctx());
    view::tag_toggle(ui, key, &l)
}

#[cfg(test)]
mod tests {
    #[test]
    fn independent_form_messages_match_generated_product_formats_in_every_language() {
        struct Restore(crate::i18n::Locale);
        impl Drop for Restore {
            fn drop(&mut self) {
                crate::i18n::set_language(self.0)
            }
        }
        let _restore = Restore(crate::i18n::language());
        let ctx = egui::Context::default();
        for &language in crate::i18n::Locale::ALL {
            crate::i18n::set_language(language);
            let l = super::labels(&ctx);
            let example = "{{旅行}} {s}.png";
            assert_eq!(
                l.format("Example: {example}", &[("example", example.into())]),
                crate::i18n::tr_format!("Example: {example}", example = example)
            );
            assert_eq!(
                l.format("Backup: {example}", &[("example", example.into())]),
                crate::i18n::tr_format!("Backup: {example}", example = example)
            );
            assert_eq!(l.format("Adjustments: {n}", &[("n", "2".into())]), crate::i18n::tr_format!("Adjustments: {n}", n = 2));
            for count in [1, 2] {
                let unknown = if count == 1 { "{s}" } else { "{s} {other}" };
                let plural = if count == 1 { "" } else { "s" };
                let ending = if count == 1 { "s" } else { "" };
                assert_eq!(
                    l.format("Unknown tag{s} {} stay{} as typed (see Tags)", &[("", unknown.into()), ("", ending.into()), ("s", plural.into())]),
                    crate::i18n::tr_format!("Unknown tag{s} {} stay{} as typed (see Tags)", unknown, ending, s = plural),
                    "{language:?}"
                );
            }
            assert_eq!(
                l.format("Insert at the cursor (also written {})", &[("", example.into())]),
                crate::i18n::tr_format!("Insert at the cursor (also written {})", example)
            );
            assert_eq!(l.format("{{date:…}} directives: {}", &[("", example.into())]), crate::i18n::tr_format!("{{date:…}} directives: {}", example));
            assert_eq!(l.format("Delete “{name}”?", &[("name", example.into())]), crate::i18n::tr_format!("Delete “{name}”?", name = example));
        }
    }
}
