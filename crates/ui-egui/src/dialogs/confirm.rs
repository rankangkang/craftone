//! Host execution for dialog confirmations. Pure command planning and stale-target checks live in
//! `lightcraft_workspace_runtime::dialogs::confirm`; this layer runs commands on the session and
//! applies host effects (album reveal, follow-up highlighting, pickers and file services).

use lightcraft_workspace_api::dialogs::common::{ALBUM_CYCLE_REASON, ALBUM_EDITING_REASON, CaptureTimeDraft, KeywordTagDraft, NewAlbumDraft};
use lightcraft_workspace_api::dialogs::keyword_set::NameError;
use lightcraft_workspace_api::edit::Transfer;
use lightcraft_workspace_runtime::dialogs::confirm::{self as plan, CommandPlan, ConfirmError, TextPromptRequest};
use serde_json::{Value, json};

use super::{Dialog, LightcraftApp};

/// Runs a command that creates an album and asks the Albums tree to open the folders down to it.
fn created_in(app: &mut LightcraftApp, command: &str, params: Value) -> Result<Value, String> {
    let r = app.run(command, params)?;
    app.ui.reveal_album = r.get("id").and_then(Value::as_u64);
    Ok(r)
}

/// The albums an Album rule in smart album `editing` picks from, in the sidebar's order: the album
/// itself and any smart album that tests it (testing it back would loop) are blocked, with why.
pub(crate) fn album_entries(cat: &lightcraft_catalog::Catalog, editing: Option<u64>) -> Vec<crate::album_picker::AlbumEntry> {
    plan::album_entries(cat, editing)
        .into_iter()
        .map(|mut entry| {
            if let Some(reason) = entry.blocked.as_deref()
                && (reason == ALBUM_EDITING_REASON || reason == ALBUM_CYCLE_REASON)
            {
                entry.blocked = Some(crate::i18n::tr(reason).to_owned());
            }
            entry
        })
        .collect()
}

fn error_text(error: ConfirmError) -> String {
    match error {
        ConfirmError::Key(key) => crate::i18n::tr(key).to_owned(),
        ConfirmError::Raw(message) => message,
        ConfirmError::KeywordSet(NameError::Duplicate(name)) => {
            crate::i18n::tr_format!("There is a keyword set “{name}” already", name = name)
        }
        ConfirmError::KeywordSet(error) => crate::i18n::tr(error.key()).to_owned(),
    }
}

fn run_plan(app: &mut LightcraftApp, plan: CommandPlan) -> Result<Value, String> {
    let mut last = Value::Null;
    for (command, params) in plan.commands {
        last = if matches!(command.as_str(), "album.create" | "album.createSmart") {
            created_in(app, &command, params)?
        } else {
            app.run(&command, params)?
        };
    }
    Ok(plan.result.unwrap_or(last))
}

pub fn confirm_dialog(app: &mut LightcraftApp, dlg: &Dialog) -> Result<Value, String> {
    if let Some(warning) = super::transfer_warning(app, dlg) {
        return Err(crate::i18n::tr(warning).into());
    }
    match dlg {
        Dialog::LightroomResult { first, .. } => {
            if let Some(first) = first {
                run_plan(app, plan::lightroom_result(*first).map_err(error_text)?)?;
                app.ui.view = crate::state::ViewMode::PhotoGrid;
            }
            Ok(Value::Null)
        }
        Dialog::SamModel { then, .. } => {
            if app.runtime().session().segmenter.installed() {
                if let Some((kind, op)) = then {
                    crate::panels::masking::begin_ai(app, kind, op)?;
                }
                return Ok(Value::Null);
            }
            let r = app.run("segment.model.download", json!({"acknowledged": true}));
            if r.is_ok() {
                app.ui.sam_downloading = true;
            }
            r
        }
        Dialog::NewAlbum { name, folder, parent, include_selected, ids } => {
            let draft = NewAlbumDraft {
                name: name.clone(),
                folder: *folder,
                parent: *parent,
                include_selected: *include_selected,
                ids: ids.clone(),
                selected: app.runtime().session().selected().len(),
            };
            run_plan(app, plan::new_album(&draft))
        }
        Dialog::RenameAlbum { id, name } => run_plan(app, plan::rename_album(*id, name)),
        Dialog::TextPrompt { value, command, params, key, scope, .. } => {
            let request = TextPromptRequest { value, command, params, key, scope: *scope };
            run_plan(app, plan::text_prompt(app.runtime().session(), &request).map_err(error_text)?)
        }
        Dialog::CaptureTime { mode, time, days, hours, minutes, zone, each } => {
            let draft =
                CaptureTimeDraft { mode: mode.clone(), time: time.clone(), days: *days, hours: *hours, minutes: *minutes, zone: *zone, each: *each };
            run_plan(app, plan::capture_time(&draft))
        }
        Dialog::LabelNames { names, save_as } => run_plan(app, plan::label_names(names, save_as)),
        Dialog::Rename { template, start } => run_plan(app, plan::rename(template, *start)),
        Dialog::RenameKeyword { from, to } => run_plan(app, plan::rename_keyword(from, to)),
        Dialog::RenamePerson { from, to, merge } => run_plan(app, plan::rename_person(from, to, *merge)),
        Dialog::KeywordTag {
            editing,
            name,
            parent,
            inside,
            synonyms,
            include_on_export,
            export_containing,
            export_synonyms,
            person,
            add_to_selected,
            reveal,
        } => {
            let draft = KeywordTagDraft {
                editing: editing.clone(),
                name: name.clone(),
                parent: parent.clone(),
                inside: *inside,
                synonyms: synonyms.clone(),
                include_on_export: *include_on_export,
                export_containing: *export_containing,
                export_synonyms: *export_synonyms,
                person: *person,
                add_to_selected: *add_to_selected,
                has_selection: !app.runtime().session().selection.ids.is_empty(),
            };
            let keyword = plan::keyword_tag(&draft, *reveal);
            let made = run_plan(app, keyword.plan)?;
            if let Some(follow) = keyword.follow {
                crate::panels::keyword_list::follow(app, &follow.from, &follow.to);
            } else if keyword.reveal {
                app.ui.reveal_keyword = made["keyword"].as_str().map(str::to_string);
            }
            Ok(made)
        }
        Dialog::DeleteKeyword { keyword, .. } => run_plan(app, plan::delete_keyword(keyword)),
        Dialog::KeywordSet { replaces, name, slots, as_new } => {
            let command = plan::keyword_set(app.runtime().session(), replaces.as_deref(), name, slots, *as_new).map_err(error_text)?;
            run_plan(app, command)
        }
        Dialog::MoveKeyword { keyword, parent } => {
            let moved = plan::move_keyword(keyword, parent.as_deref());
            let made = run_plan(app, moved.plan)?;
            crate::panels::keyword_list::follow(app, &moved.follow.from, &moved.follow.to);
            Ok(made)
        }
        Dialog::MergeKeywords { from, into } => run_plan(app, plan::merge_keywords(from, into)),
        Dialog::AutoStack { gap } => run_plan(app, plan::auto_stack(*gap)),
        Dialog::DenoiseModel { info, accepted } => crate::panels::denoise::install(app, info, *accepted),
        Dialog::FaceModel { path, info, accepted } => crate::panels::faces::install(app, path, info, *accepted),
        Dialog::ExportHistory { .. }
        | Dialog::AllMetadata { .. }
        | Dialog::CameraReport { .. }
        | Dialog::SystemInfo { .. }
        | Dialog::WhatsNew
        | Dialog::Welcome { .. } => Ok(Value::Null),
        Dialog::Cull { reject_below, pick_best, stack_groups, burst_gap, similarity, reset_bursts } => {
            app.ui.cull_burst = Some((*burst_gap, *similarity));
            app.ui.cull_stack = *stack_groups;
            run_plan(app, plan::cull(*reject_below, *pick_best, *stack_groups, *burst_gap, *similarity, *reset_bursts))
        }
        Dialog::SmartRules { id, name, rules, parent, allow_matching, .. } => {
            let planned = plan::smart_rules(app.runtime().session(), *id, name, rules, *parent, *allow_matching).map_err(error_text)?;
            run_plan(app, planned)
        }
        Dialog::NewSmartAlbum { name, parent } => run_plan(app, plan::new_smart_album(name, *parent)),
        Dialog::CreatePreset { name, group, groups } => run_plan(app, plan::create_preset(name, group, groups)),
        Dialog::ContactSheet { options } => run_plan(app, plan::contact_sheet(options)),
        Dialog::SlideshowExport { settings } => run_plan(app, plan::slideshow_export(settings)),
        Dialog::Print => run_plan(app, plan::print()),
        Dialog::SyncSelection { groups, .. } | Dialog::PasteSettings { groups, .. } | Dialog::CopySettings { groups } => {
            let action = match dlg {
                Dialog::SyncSelection { .. } => Transfer::Sync,
                Dialog::PasteSettings { .. } => Transfer::Paste,
                _ => Transfer::Copy,
            };
            run_plan(app, plan::settings_transfer(action, groups, app.ui.replace_local_edits))
        }
        Dialog::ExportVariants { dir, variants, .. } => run_plan(app, plan::export_variants(dir, variants)),
        Dialog::Export { opts, full_size, resize, limit_kb, dir, photos, .. } => {
            let ids: Vec<u64> = photos.as_ref().map(|(_, photos)| photos.iter().map(|id| id.0).collect()).unwrap_or_default();
            let selected = photos.as_ref().map(|(library, _)| (*library, ids.as_slice()));
            let planned = plan::export(opts, *full_size, resize, *limit_kb, dir, selected, app.runtime().library_generation()).map_err(error_text)?;
            run_plan(app, planned)
        }
        Dialog::Merge { opts } => crate::merge::start_final(app, opts),
        Dialog::Import { opts } => crate::import::start(app, opts),
        Dialog::ConfirmRejected { review } => run_plan(app, plan::confirm_rejected(review)),
        Dialog::ConfirmDelete { .. } => run_plan(app, plan::confirm_delete()),
        Dialog::EmptyRecentlyDeleted { ids, paths, library, .. } => {
            let planned = plan::empty_recently_deleted(app.runtime().session(), ids, paths.as_ref(), *library, dlg.waits_for_path_copy())
                .map_err(error_text)?;
            run_plan(app, planned)
        }
        Dialog::MovePhotos { ids, folder, dont_ask, library, .. } => {
            plan::move_photos_check(app.runtime().session(), *library).map_err(error_text)?;
            let moved = crate::panels::left::move_photos(app, Some(ids), folder)?;
            if *dont_ask && moved > 0 {
                app.ui.settings.ask_before_move = false;
            }
            Ok(json!({"moved": moved}))
        }
        Dialog::LightroomCatalog { catalog, .. } => run_plan(app, plan::lightroom_catalog(catalog.as_deref())),
        d @ Dialog::LightroomDestination { .. } => crate::lightroom_destination::confirm(app, d),
        Dialog::LensDatabase { dir, mirrors } => {
            crate::lens_db::download(app, std::path::Path::new(dir), mirrors.clone()).map(|()| json!({"downloading": true}))
        }
        Dialog::SaveEffect { name, group, fields, amount, brush } => {
            crate::panels::mask_effects::save_confirm(app, name, group, fields, *amount, *brush)
        }
        Dialog::DeleteEffects { names } => run_plan(app, plan::delete_effects(names)),
        Dialog::DeletePresetGroup { name, ids, library } => {
            let planned = plan::delete_preset_group(app.runtime().session(), name, ids, *library).map_err(error_text)?;
            run_plan(app, planned)
        }
        Dialog::RemoveFolder { path, disk, .. } => run_plan(app, plan::remove_folder(path, *disk)),
        d @ Dialog::SynchronizeFolder { .. } => crate::sync::confirm(app, d),
        Dialog::About
        | Dialog::Shortcuts
        | Dialog::Settings { .. }
        | Dialog::ManageEffects { .. }
        | Dialog::ViewOptions
        | Dialog::MergeResult { .. } => Ok(Value::Null),
    }
}
