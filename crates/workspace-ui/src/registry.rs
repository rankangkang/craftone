//! Per-pass interaction geometry shared by independent controls and automation.
use egui::Rect;
/// Record whether photos are being carried as the frame starts, for [`context_menu`] to read. A
/// drag left over without its button (full screen skips the code that ends it) is not carrying.
pub fn set_carrying(ctx: &egui::Context, carrying: bool) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique("lc-carrying"), carrying));
}

pub fn carrying(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<bool>(egui::Id::unique("lc-carrying"))).unwrap_or(false)
}

/// The real egui widget that owns a registered automation rectangle.
///
/// Automation ids are names for scripts; egui hit-tests widget [`egui::Id`]s in a [`egui::LayerId`].
/// [`register`] records a small non-interactive probe with the registered rect so the control
/// channel can ask egui itself whether that rectangle owns the pointer, rather than guessing from
/// unrelated interactive rectangles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WidgetHit {
    pub id: egui::Id,
    pub layer_id: egui::LayerId,
    /// The widget's clipped interaction rectangle in its layer's local coordinates, recorded in
    /// the same pass as the registration. Delivery checks this instead of calling
    /// `Context::read_response` before the next pass: at that point `read_response` can still see
    /// the pass before the registry that was just published.
    pub interact_rect: Rect,
    /// Whether the widget takes input. A disabled readout is still a valid automation target, but a
    /// hover shortcut must not capture keys for it.
    pub enabled: bool,
}

#[derive(Clone, Default)]
pub struct Registry {
    pub rects: Vec<(String, Rect)>,
    pub hits: Vec<(String, WidgetHit)>,
    /// How many times each automation id was registered in this pass (for stable duplicate probe
    /// ids). A map keeps registration linear; scanning `rects` would make a pass O(N²).
    occurrences: std::collections::HashMap<String, usize>,
}

/// Record a widget's automation id and screen rect for this frame, and register a hover probe at
/// the same rectangle in the current UI layer.
///
/// The probe senses hover only (no click or drag), so it never takes a click from the widget it
/// describes. It records the current UI layer and its clipped `Response::interact_rect` in the
/// same pass, and the control channel asks egui for the top-most interactable layer at the point.
/// A probe below a non-modal foreground/dim overlay is therefore refused without ever pressing the
/// overlay. A point below the top modal dialog is instead left to egui's modal routing: the dialog
/// consumes it, or a click on the backdrop closes the dialog, and no background widget is pressed.
pub fn register(ui: &egui::Ui, id: impl Into<String>, rect: Rect) {
    register_with_tooltip(ui, id, rect, None);
}

/// Adds guidance to the existing hover-only automation probe; never creates a second hit owner.
pub fn register_with_tooltip(ui: &egui::Ui, id: impl Into<String>, rect: Rect, hint: Option<&str>) {
    let ctx = ui.ctx();
    let registry = egui::Id::unique("lc-registry");
    let id = id.into();
    // Stable across frames even when unrelated widgets come and go: the probe id names the
    // automation id (and a duplicate occurrence of the same id in this pass), not its position.
    let duplicate = ctx.data_mut(|d| {
        let registry = d.get_temp_mut_or_default::<Registry>(registry);
        let occurrence = registry.occurrences.entry(id.clone()).or_insert(0);
        let duplicate = *occurrence;
        *occurrence = occurrence.saturating_add(1);
        duplicate
    });
    let hit = rect.is_finite().then(|| {
        let id = egui::Id::unique(("lc-automation-hit", id.as_str(), duplicate));
        let response = ui.interact(rect, id, egui::Sense::hover());
        if let Some(hint) = hint {
            craft::ui::contract::tooltip::attach(&response, &hint.to_owned().into());
        }
        WidgetHit { id, layer_id: response.layer_id, interact_rect: response.interact_rect, enabled: response.enabled() }
    });
    ctx.data_mut(|d| {
        let registry = d.get_temp_mut_or_default::<Registry>(registry);
        registry.rects.push((id.clone(), rect));
        if let Some(hit) = hit {
            registry.hits.push((id, hit));
        }
    });
}

/// Record a widget whose real egui [`egui::Response`] is available. More precise than
/// [`register`]'s hover probe: the response carries the widget's own id, layer and clipped
/// geometry, and remains a valid automation target when disabled (`ui.clickWidget` on a disabled
/// control is a successful no-op, which is the documented automation semantics).
pub fn register_response(id: impl Into<String>, rect: Rect, response: &egui::Response) {
    let hit = WidgetHit { id: response.id, layer_id: response.layer_id, interact_rect: response.interact_rect, enabled: response.enabled() };
    register_hit(&response.ctx, id, rect, hit);
}

/// [`register_response`] from a recorded [`WidgetHit`] and the context to publish in, for a caller that holds no
/// `egui::Response` (a stored one would keep its `Context` alive from the context's own memory).
pub fn register_hit(ctx: &egui::Context, id: impl Into<String>, rect: Rect, hit: WidgetHit) {
    let id = id.into();
    ctx.data_mut(|d| {
        let registry = d.get_temp_mut_or_default::<Registry>(egui::Id::unique("lc-registry"));
        registry.rects.push((id.clone(), rect));
        registry.hits.push((id, hit));
    });
}

/// Whether a click on `response` this pass was the pointer's, released on it however long it was held, and not Enter,
/// Space, a menu row's letter or a screen reader's click. For a framework control whose output doesn't say how it
/// was activated (a menu row): the framework marks a pointer click `CLICKED` and every other activation
/// `FAKE_PRIMARY_CLICKED`. egui's `clicked_by` also wants egui's own click, which a press held longer than egui's
/// click duration is not.
///
/// The same test as the framework's own crate-private `pointer_clicked` (craft `ui-contract`,
/// `runtime/egui/response.rs`). It goes once craft's `MenuItemOutput` carries the row's activation, as a framework
/// component's `cx.activation()` does; `tests::masking::a_slow_pointer_pick_still_waits_for_a_drag` and
/// `tests::canvas_keys::gradients_are_placed_by_keyboard` fail if the flag rule changes before then.
pub fn pointer_clicked(response: &egui::Response) -> bool {
    response.flags.contains(egui::response::Flags::CLICKED)
}

/// Whether `response` sits on a layer that takes input: a menu body still fading out after it closed does not, and
/// publishes no automation targets.
pub fn on_live_layer(response: &egui::Response) -> bool {
    egui::AreaState::load(&response.ctx, response.layer_id.id).is_none_or(|state| state.interactable)
}

/// A click pressed and released within this one pass on `response` (a host that delivers a whole click in one batch).
/// The framework's own gesture needs to see the press before the release; egui still reports such a click.
/// An assistive technology's Click on the response's own node counts too.
pub fn same_pass_click(response: &egui::Response) -> bool {
    let ctx = &response.ctx;
    if !response.enabled() {
        return false;
    }
    let at = |pressed: bool| {
        ctx.input(|i| {
            i.events.iter().find_map(|event| match event {
                egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: p, .. } if *p == pressed => Some(*pos),
                _ => None,
            })
        })
    };
    let pointer = match (at(true), at(false)) {
        (Some(down), Some(up)) => {
            response.interact_rect.contains(down)
                && response.interact_rect.contains(up)
                && ctx.layer_id_at(down) == Some(response.layer_id)
                // The press and the release alone would also accept a drag that ends back on the widget: egui drops
                // a click whose pointer travelled past its click distance (or was held past its click time) before
                // the release. Only a click it recognized is a click.
                && ctx.input(|i| i.pointer.button_clicked(egui::PointerButton::Primary))
        }
        _ => false,
    };
    pointer || ctx.input(|i| i.has_accesskit_action_request(response.id, egui::accesskit::Action::Click))
}

/// Adds `response` (its id, layer and clipped rect) as a second hit owner of the widget registered as `id`, without a
/// second rectangle: for a widget whose own response and one of its parts both name it (a text field and its text).
pub fn add_hit(id: &str, response: &egui::Response) {
    response.ctx.data_mut(|d| {
        let registry = d.get_temp_mut_or_default::<Registry>(egui::Id::unique("lc-registry"));
        registry.hits.push((
            id.to_owned(),
            WidgetHit { id: response.id, layer_id: response.layer_id, interact_rect: response.interact_rect, enabled: response.enabled() },
        ));
    });
}

/// Record painted geometry that has no interactive egui widget of its own (a preview image, a
/// drop card). `ui.clickWidget` will not press it: there is no widget hit to own the press.
pub fn register_geometry(ctx: &egui::Context, id: impl Into<String>, rect: Rect) {
    let id = id.into();
    ctx.data_mut(|d| d.get_temp_mut_or_default::<Registry>(egui::Id::unique("lc-registry")).rects.push((id, rect)));
}

/// Esc was handled this frame by something nested (an open popup closed on it): containers such
/// as dialogs shouldn't close too. Keyed to the frame, so it lapses by itself on the next one.
pub fn take_escape(ctx: &egui::Context) {
    let frame = ctx.cumulative_frame_nr();
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique("lc-escape-taken"), frame));
}

/// Whether [`take_escape`] was called this frame.
pub fn escape_taken(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<u64>(egui::Id::unique("lc-escape-taken"))) == Some(ctx.cumulative_frame_nr())
}

/// Take this pass's registered rectangles and their egui hit owners. The app publishes both only
/// for a completed, nondiscarded pass.
pub fn take_registries(ctx: &egui::Context) -> (Vec<(String, Rect)>, Vec<(String, WidgetHit)>) {
    let registry = ctx.data_mut(|d| std::mem::take(d.get_temp_mut_or_default::<Registry>(egui::Id::unique("lc-registry"))));
    (registry.rects, registry.hits)
}

/// Take only the registered rectangles (for unit tests that inspect layout).
pub fn take_registry(ctx: &egui::Context) -> Vec<(String, Rect)> {
    take_registries(ctx).0
}

pub fn announce_disclosure(resp: &egui::Response, enabled: bool, expanded: bool, label: impl ToString) {
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::DisclosureTriangle, enabled, label.to_string()));
    resp.ctx.accesskit_node_builder(resp.id, |node| node.set_expanded(expanded));
}
