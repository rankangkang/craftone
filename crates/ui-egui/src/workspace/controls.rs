use egui::Id;

use crate::LightcraftApp;

fn photo_key() -> Id {
    Id::unique("workspace-parameter-owner")
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Owner {
    library: u64,
    photo: Option<lightcraft_workspace_api::PhotoRef>,
    spot: Option<usize>,
    eye: usize,
    component: Option<usize>,
    inspector: crate::state::RightPanel,
    mask: Option<u32>,
    mode: super::Mode,
}

pub(crate) fn set_photo(app: &LightcraftApp, ctx: &egui::Context) {
    let owner = super::mode(&app.ui).map(|mode| Owner {
        library: app.session.library_generation(),
        photo: app.session.active().map(|id| lightcraft_workspace_runtime::photos::key(&app.session, id)),
        spot: app.session.active_spot,
        eye: app.ui.eye,
        component: crate::panels::masking::focused(app),
        inspector: app.ui.right,
        mask: app.session.active_mask,
        mode,
    });
    ctx.data_mut(|d| {
        let prior = d.get_temp::<(Option<Owner>, u64)>(photo_key()).unwrap_or_default();
        if prior.0 != owner {
            d.insert_temp(photo_key(), (owner, prior.1.wrapping_add(1)));
        }
    });
}

pub(crate) fn in_workspace(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<(Option<Owner>, u64)>(photo_key())).is_some_and(|(owner, _)| owner.is_some())
}

pub(crate) fn parameter_id(ui: &egui::Ui, control: &str, salt: Id) -> Id {
    let epoch = ui.data(|d| d.get_temp::<(Option<Owner>, u64)>(photo_key())).unwrap_or_default().1;
    ui.scope_id().with((control, epoch, salt))
}

pub(crate) fn parameter_scope(ui: &egui::Ui, salt: Id) -> lightcraft_workspace_ui::basic::Scope {
    let epoch = ui.data(|d| d.get_temp::<(Option<Owner>, u64)>(photo_key())).unwrap_or_default().1;
    lightcraft_workspace_ui::basic::Scope { epoch, salt }
}
