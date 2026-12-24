use crate::{labels::Labels, theme::Tokens};
use lightcraft_workspace_api::files::TemplateHelp;

/// Reserve the actual translated tag button width beside a template field.
pub fn tag_field_width(ui: &egui::Ui, labels: &Labels) -> f32 {
    (ui.available_width() - crate::text_button::size(ui, labels.text("Tags")) - ui.spacing().item_spacing.x).max(80.0)
}

/// The "Tags" toggle beside a template field (`button:<key>Tags`); returns whether the tag help
/// ([`tag_help`]) is open.
pub fn tag_toggle(ui: &mut egui::Ui, key: &str, labels: &Labels) -> bool {
    let id = egui::Id::unique((key, "tags-open"));
    let mut open = ui.ctx().data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
    let r = crate::text_button::show(ui, &format!("{key}Tags"), labels.text("Tags"), open)
        .on_hover_text(labels.text("Show the template tags; click one to insert it"));
    if r.clicked() {
        open = !open;
        ui.ctx().data_mut(|d| d.insert_temp(id, open));
    }
    open
}

/// "Unknown tag {x} stays as typed" under a template field, when it has one. The row is always laid out, empty when
/// there is no unknown tag: a warning that appears or goes as the template is typed must not resize the dialog and
/// move the fields below it (or, in a centred dialog, the field above it) out from under the pointer.
pub fn unknown_tags_warning(ui: &mut egui::Ui, unknown: &[String], labels: &Labels) {
    let text = if unknown.is_empty() {
        String::new()
    } else {
        let s = if unknown.len() == 1 { "" } else { "s" };
        labels.format(
            "Unknown tag{s} {} stay{} as typed (see Tags)",
            &[("", unknown.join(" ")), ("", if unknown.len() == 1 { "s" } else { "" }.into()), ("s", s.into())],
        )
    };
    let colour = Tokens::get(ui.ctx()).caution;
    // An empty label still takes the row's line height, so the body's height is the same with and without a warning.
    ui.label(egui::RichText::new(text).color(colour));
}

/// Insert `tag` at the text cursor of the template field `edit_id` (replacing its selection); appended when the
/// field never had a cursor. While the field is being edited its draft is the framework's, so the field takes the
/// tag in its next pass at its caret ([`template_field`]); otherwise it goes into `text` now and the caret ends up
/// after it.
pub fn insert_at_cursor(ctx: &egui::Context, edit_id: egui::Id, text: &mut String, tag: &str) {
    use egui::text::{CCursor, CCursorRange};
    if crate::text_field::has_focus_id(ctx, edit_id) {
        ctx.data_mut(|d| d.insert_temp(edit_id.with("lc-pending-tag"), tag.to_owned()));
        ctx.request_repaint();
        return;
    }
    // the framework field keeps its caret on its text part
    let part = crate::text_field::text_id(edit_id);
    let state = egui::text_edit::TextEditState::load(ctx, part).or_else(|| egui::text_edit::TextEditState::load(ctx, edit_id)).unwrap_or_default();
    let n = text.chars().count();
    let (a, b) = state.cursor.char_range().map_or((n, n), |r| {
        let (x, y) = (r.primary.index.0.min(n), r.secondary.index.0.min(n));
        (x.min(y), x.max(y))
    });
    let byte = |c: usize| text.char_indices().nth(c).map_or(text.len(), |(i, _)| i);
    let (ba, bb) = (byte(a), byte(b));
    text.replace_range(ba..bb, tag);
    let mut state = egui::text_edit::TextEditState::load(ctx, part).unwrap_or_default();
    state.cursor.set_char_range(Some(CCursorRange::one(CCursor::new(a + tag.chars().count()))));
    state.store(ctx, part);
}

/// A template field (folder template, file names) on the framework's text field, its tags inserted at its caret
/// ([`insert_at_cursor`]). Registered as `name`.
pub fn template_field(ui: &mut egui::Ui, name: &str, label: &str, value: &mut String, edit_id: egui::Id, hint: &str, width: f32) {
    use craft::ui::contract::{Bind, Props as _, Show as _};
    use craft::ui::text::TextField;
    let live = !ui.is_sizing_pass() && !craft::ui::runtime::measure::active(ui.ctx());
    let pending =
        if live { ui.ctx().data_mut(|d| d.remove_temp::<String>(edit_id.with("lc-pending-tag"))).filter(|tag| !tag.is_empty()) } else { None };
    let width = width.min(ui.available_width()).max(1.0);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, ui.spacing().interact_size.y.max(24.0)), egui::Sense::hover());
    let mut field = TextField::new(label.to_owned(), Bind::bound(value)).id(edit_id).placeholder(hint.to_owned()).limit(None);
    if let Some(tag) = pending {
        field = field.replace_selection(tag);
    }
    let shown = field.show_at(ui, rect);
    if live {
        crate::registry::register_response(name, rect, &shown.response);
    }
}

/// The template tag help: every tag (from the engine's one list, `rename::TOKENS`) with its
/// meaning and an example, the `{date:…}` directives and how templates behave. Clicking a tag
/// (`button:<key>Tag-<i>`) inserts it at the cursor of the field `edit_id`.
pub fn tag_help(ui: &mut egui::Ui, key: &str, text: &mut String, edit_id: egui::Id, help: &TemplateHelp, labels: &Labels) {
    let t = Tokens::get(ui.ctx());
    egui::Frame::new().fill(t.inset).corner_radius(4.0).inner_margin(6.0).show(ui, |ui| {
        ui.label(
            egui::RichText::new(labels.text("Click a tag to insert it. Examples are for IMG_0042.CR3 taken 14 Jan 2026, 05:58:48."))
                .color(t.text_dim)
                .small(),
        );
        egui::ScrollArea::vertical().id_salt((key, "tags")).max_height(170.0).show(ui, |ui| {
            egui::Grid::new((key, "tag-grid")).num_columns(3).spacing([10.0, 2.0]).show(ui, |ui| {
                for (i, tok) in help.tokens.iter().enumerate() {
                    use craft::ui::contract::{Props as _, Show as _};
                    let tip = if tok.aliases.is_empty() {
                        labels.text("Insert at the cursor").to_string()
                    } else {
                        labels.format("Insert at the cursor (also written {})", &[("", tok.aliases.join(", "))])
                    };
                    let r = craft::ui::buttons::Button::new(tok.tag.to_owned())
                        .id_salt((key, "tag", i))
                        .size(craft::theme::ControlSize::Sm)
                        .tooltip(tip)
                        .show(ui);
                    let measuring = ui.is_sizing_pass() || craft::ui::runtime::measure::active(ui.ctx());
                    if !measuring {
                        crate::registry::register_response(format!("button:{key}Tag-{i}"), r.response.rect, &r.response);
                    }
                    if !measuring && r.clicked() {
                        insert_at_cursor(ui.ctx(), edit_id, text, tok.tag);
                    }
                    ui.label(egui::RichText::new(labels.text(tok.meaning)).color(t.text_label));
                    ui.label(egui::RichText::new(tok.example.as_str()).monospace().color(t.text_dim));
                    ui.end_row();
                }
            });
            let directives: Vec<String> = help.directives.iter().map(|(d, m)| format!("{d} {}", labels.text(m))).collect();
            ui.label(egui::RichText::new(labels.format("{{date:…}} directives: {}", &[("", directives.join(" · "))])).color(t.text_dim).small());
            for n in help.notes {
                ui.label(egui::RichText::new(format!("• {}", labels.text(n))).color(t.text_dim).small());
            }
        });
    });
}

pub const KEYS: &[&str] = &[
    "",
    " ",
    " · ",
    ", ",
    "Click a tag to insert it. Examples are for IMG_0042.CR3 taken 14 Jan 2026, 05:58:48.",
    "Insert at the cursor",
    "Insert at the cursor (also written {})",
    "Show the template tags; click one to insert it",
    "Tags",
    "Unknown tag {x} stays as typed",
    "Unknown tag{s} {} stay{} as typed (see Tags)",
    "button:{key}Tag-{i}",
    "lc-pending-tag",
    "s",
    "tag",
    "tag-grid",
    "tags",
    "tags-open",
    "{d} {}",
    "{key}Tags",
    "{{date:…}} directives: {}",
    "• {}",
];
