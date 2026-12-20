//! Host adapters for the shared Settings controls.

use lightcraft_workspace_ui::settings::controls as shared;

pub(crate) fn live(ui: &egui::Ui) -> bool {
    shared::live(ui)
}

#[cfg(test)]
pub(crate) fn parse_hex(text: &str) -> Option<[u8; 3]> {
    shared::parse_hex(text)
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
