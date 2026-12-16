use crate::{LightcraftApp, widgets::SliderOut};
use lightcraft_workspace_api::edit::{Adjustment, BasicSection};
use lightcraft_workspace_runtime::edit as runtime;
use lightcraft_workspace_ui::{basic as view, labels::Labels};
pub(super) fn show(app: &mut LightcraftApp, ui: &mut egui::Ui, id: lightcraft_catalog::PhotoId, kind: BasicSection) {
    let Some(model) = app.caches.basic.read(&app.session, id) else { return };
    let rows = match kind {
        BasicSection::Effects => &model.effects,
        BasicSection::Calibration => &model.calibration,
    };
    let language = crate::i18n::language();
    let key = egui::Id::unique(("workspace-basic-text", kind == BasicSection::Effects));
    let words =
        if let Some((_, words)) = ui.data(|d| d.get_temp::<(crate::i18n::Locale, std::sync::Arc<Labels>)>(key)).filter(|(l, _)| *l == language) {
            words
        } else {
            let mut keys = view::KEYS.to_vec();
            keys.extend(rows.iter().map(|r| r.label));
            let words = std::sync::Arc::new(Labels::new(keys.into_iter().map(|key| {
                (
                    key,
                    match key {
                        "{name} value" => crate::i18n::tr_format!("{name} value", name = "{name}"),
                        "{name} — double-click to reset it" => crate::i18n::tr_format!("{name} — double-click to reset it", name = "{name}"),
                        "Reset {name}" => crate::i18n::tr_format!("Reset {name}", name = "{name}"),
                        "Enter a number from {min} to {max}. Esc cancels." => {
                            crate::i18n::tr_format!("Enter a number from {min} to {max}. Esc cancels.", min = "{min}", max = "{max}")
                        }
                        _ => crate::i18n::tr(key).to_owned(),
                    },
                )
            })));
            ui.data_mut(|d| d.insert_temp(key, (language, words.clone())));
            words
        };
    let ctx = ui.ctx().clone();
    let scope = crate::workspace::parameter_scope(ui, egui::Id::unique(app.session.active()));
    let mut shown = view::group(ui, &model, kind, scope, &words, crate::widgets::text_field::options(&ctx));
    let real = !ui.is_sizing_pass() && !craft::ui::runtime::measure::active(ui.ctx());
    for placed in shown.rows {
        if kind == BasicSection::Effects
            && placed.index == 3
            && real
            && let Some(index) = shown.vignette.take()
            && let Err(e) = runtime::vignette_style(&app.session, model.photo, index).and_then(|(id, p)| app.run(id, p))
        {
            app.toast_error(ui.ctx(), e);
        }
        let Some(s) = rows.get(placed.index) else { continue };
        let Some(spec) = lightcraft_develop::controls::find(s.parameter.id) else { continue };
        if placed.entry.focused {
            crate::widgets::note_slider_focus(ui.ctx(), placed.row.id);
        }
        let input = placed.entry.input;
        let mut out = SliderOut { drag_started: input.begin, drag_stopped: input.end, cancelled: input.cancel, value: None };
        if let Some(motion) = input.motion {
            let v = runtime::resolve(spec, s.parameter.value, motion);
            if (v - s.parameter.value).abs() > 1e-12 || matches!(motion, lightcraft_workspace_api::edit::Motion::Reset) {
                out.value = Some(v);
            } else if input.begin && input.end {
                out = SliderOut::default();
            }
        }
        let value = out.value.unwrap_or(s.parameter.value);
        let display = out.value.map(|v| runtime::shown_value(spec, v));
        view::paint(ui, &placed, s, runtime::parameter(spec, value, s.parameter.enabled), display.as_deref().unwrap_or(&s.shown), &words);
        if real && runtime::target(&app.session, lightcraft_workspace_api::edit::Object::Global).is_some_and(|t| t.photo == model.photo) {
            crate::workspace::editing::apply(app, spec, out, Adjustment::Global(spec.id));
        }
    }
}
