//! Host adapters for the shared Settings controls.

use lightcraft_workspace_ui::settings::controls as shared;

pub(crate) use lightcraft_workspace_ui::settings::controls::Step;

pub(crate) fn live(ui: &egui::Ui) -> bool {
    shared::live(ui)
}

pub(crate) fn owner(name: &str) -> egui::Id {
    shared::owner(name)
}

pub(crate) fn button(ui: &mut egui::Ui, name: &str, label: &str, enabled: bool) -> bool {
    shared::button(ui, name, crate::i18n::tr(label), enabled)
}

pub(crate) struct Shape<'a> {
    pub label: &'a str,
    pub lo: f64,
    pub hi: f64,
    pub unit: &'a str,
    pub step: f64,
    pub log: bool,
}

pub(crate) fn slider(ui: &mut egui::Ui, owner: egui::Id, name: &str, shape: &Shape<'_>, value: f64) -> Vec<Step> {
    let shape = shared::Shape { label: crate::i18n::tr(shape.label), lo: shape.lo, hi: shape.hi, unit: shape.unit, step: shape.step, log: shape.log };
    shared::slider(ui, owner, name, &shape, value)
}

#[cfg(test)]
pub(crate) fn parse_hex(text: &str) -> Option<[u8; 3]> {
    shared::parse_hex(text)
}

pub(crate) fn colour(ui: &mut egui::Ui, owner: egui::Id, name: &str, label: &str, value: [u8; 3]) -> Option<[u8; 3]> {
    let channels = ["Red", "Green", "Blue"].map(crate::i18n::tr);
    shared::colour(ui, owner, name, crate::i18n::tr(label), channels, crate::i18n::tr("Hex"), value)
}

#[cfg(test)]
mod tests {
    use super::parse_hex;

    #[test]
    fn hex_colours_read_with_or_without_the_hash_and_in_short_form() {
        assert_eq!(parse_hex("#203040"), Some([0x20, 0x30, 0x40]));
        assert_eq!(parse_hex("ff8000"), Some([0xff, 0x80, 0x00]));
        assert_eq!(parse_hex(" #f80 "), Some([0xff, 0x88, 0x00]));
        assert_eq!(parse_hex("#12345"), None);
        assert_eq!(parse_hex("#gg0000"), None);
        assert_eq!(parse_hex("#é0000"), None);
        assert_eq!(parse_hex(""), None);
    }
}
