//! MCP helpers for the engine's agent workflows: version tokens, atomic batches, persisted jobs,
//! independent browsing and contact sheets, develop drafts, and 1:1 tiles.

use serde_json::{Map, Value, json};

use crate::backend::Backend;
use crate::tools::{ToolResult, tool};

fn annotated(mut value: Value, title: &str, read_only: bool) -> Value {
    value["annotations"] = json!({
        "title": title,
        "readOnlyHint": read_only,
        "destructiveHint": !read_only,
        "idempotentHint": read_only,
        "openWorldHint": false,
    });
    value
}

fn read_tool(name: &str, title: &str, description: &str, properties: Value, required: &[&str]) -> Value {
    annotated(tool(name, title, description, properties, required), title, true)
}

fn write_tool(name: &str, title: &str, description: &str, properties: Value, required: &[&str]) -> Value {
    annotated(tool(name, title, description, properties, required), title, false)
}

fn photo_ids_schema(description: &str) -> Value {
    json!({"type": "array", "items": {"type": "integer"}, "description": description})
}

fn rect_schema(description: &str) -> Value {
    json!({
        "type": "array",
        "items": {"type": "number"},
        "minItems": 4,
        "maxItems": 4,
        "description": description,
    })
}

fn point_schema(description: &str) -> Value {
    json!({
        "type": "array",
        "items": {"type": "number"},
        "minItems": 2,
        "maxItems": 2,
        "description": description,
    })
}

fn apply_batch_items_schema() -> Value {
    json!({
        "type": "array",
        "minItems": 1,
        "description": "Per-photo edits; every item is validated before anything is written",
        "items": {
            "type": "object",
            "additionalProperties": false,
            "required": ["photoId"],
            "properties": {
                "photoId": {"type": "integer"},
                "expectedVersion": {"type": "string", "description": "Photo version token; a mismatch aborts the whole batch"},
                "develop": {
                    "type": "object",
                    "additionalProperties": {"type": "number"},
                    "description": "Develop controls to set, e.g. {\"light.exposure\": 0.5}"
                },
                "rating": {"type": "integer", "description": "Star rating 0..5"},
                "flag": {"type": "string", "enum": ["pick", "reject", "none"]},
                "label": {
                    "type": ["string", "null"],
                    "description": "Color label: red, yellow, green, blue, purple, none; null clears it"
                },
                "title": {"type": "string"},
                "caption": {"type": "string"},
                "addKeywords": {"type": "array", "items": {"type": "string"}},
                "removeKeywords": {"type": "array", "items": {"type": "string"}}
            }
        }
    })
}

/// The Wave 4/5 agent helpers, listed alongside the shared core tools.
pub(crate) fn helper_tools() -> Vec<Value> {
    vec![
        read_tool(
            "photo_versions",
            "Photo versions",
            "Read version tokens and history lengths for one photo, `ids`, or the current selection without changing the selection. Pass a token as `expectedVersion` to reject stale writes.",
            json!({
                "id": {"type": "integer", "description": "Photo id"},
                "ids": photo_ids_schema("Photo ids (default: the current selection)"),
            }),
            &[],
        ),
        write_tool(
            "apply_batch",
            "Apply photo batch",
            "Apply per-photo develop, rating, flag, label and metadata edits atomically: every item is checked first, a conflict or error writes nothing, and a successful batch is one undo step. Replaying the same `requestId` and payload returns the stored result with `replayed: true`.",
            json!({
                "items": apply_batch_items_schema(),
                "label": {"type": "string", "description": "History/undo label (default: Agent Batch)"},
                "requestId": {"type": "string", "description": "Idempotency key for safe retries"},
                "dryRun": {"type": "boolean", "description": "Validate and preview changes without writing"},
            }),
            &["items"],
        ),
        read_tool(
            "jobs_list",
            "List agent jobs",
            "List persisted copy-import and export jobs with kind, id, status, creation time, summary and whether each can be resumed. `verify` re-reads import files without changing them.",
            json!({
                "kind": {"type": "string", "enum": ["all", "import", "export"], "description": "Job kind (default: all)"},
                "verify": {"type": "boolean", "description": "Verify persisted copy-import files (default: false)"},
            }),
            &[],
        ),
        write_tool(
            "job_resume",
            "Resume agent job",
            "Resume a persisted copy-import or export job. `dryRun` reports what would happen without writing files. Access is limited to the configured automation roots.",
            json!({
                "kind": {"type": "string", "enum": ["import", "export"]},
                "id": {"type": "string", "description": "Job id (default: newest resumable job of this kind)"},
                "dryRun": {"type": "boolean", "description": "Check the job without writing files or records"},
            }),
            &["kind"],
        ),
        read_tool(
            "browse_open",
            "Open browse session",
            "Freeze matching photo ids in an independent browse session without changing the user's view, filter or selection. Returns `{sessionId, total, pageSize, pageCount, cursor}`.",
            json!({
                "ids": photo_ids_schema("Explicit photo ids to freeze"),
                "album": {"type": "integer", "description": "Only photos in this album"},
                "search": {"type": "string", "description": "Catalog search text"},
                "minRating": {"type": "integer", "description": "Minimum star rating 0..5"},
                "flag": {"type": "string", "enum": ["pick", "reject", "none"]},
                "label": {"type": "string", "enum": ["red", "yellow", "green", "blue", "purple", "none"]},
                "sort": {"type": "string", "description": "Sort key such as captureDate, fileName, rating or editDate"},
                "descending": {"type": "boolean", "description": "Reverse the sort order"},
                "pageSize": {"type": "integer", "description": "Photos per page (default 16, clamped 1..64)"},
            }),
            &[],
        ),
        read_tool(
            "browse_page",
            "Read browse page",
            "Read one page from an independent browse session. Items carry 1-based page `index`, `photoId`, `versionToken` and metadata. `page` and `offset` are 0-based; `advance: true` moves the session cursor.",
            json!({
                "sessionId": {"type": "string"},
                "page": {"type": "integer", "description": "0-based page index"},
                "offset": {"type": "integer", "description": "0-based photo offset (overrides page)"},
                "limit": {"type": "integer", "description": "Items per page (clamped 1..64)"},
                "advance": {"type": "boolean", "description": "Move the session cursor past this page"},
            }),
            &["sessionId"],
        ),
        read_tool(
            "browse_close",
            "Close browse session",
            "Discard an independent browse session. The user's view, filter and selection are untouched.",
            json!({"sessionId": {"type": "string"}}),
            &["sessionId"],
        ),
        read_tool(
            "contact_sheet_page",
            "Contact sheet page",
            "Render a numbered contact sheet for a browse session page or explicit `ids` (at most 36 photos). Returns a native MCP image block plus `{width, height, columns, rows, cells}` metadata; the user's view and selection do not change.",
            json!({
                "sessionId": {"type": "string", "description": "Browse session to page (pass this or `ids`)"},
                "page": {"type": "integer", "description": "0-based page in the browse session (default: session cursor)"},
                "ids": photo_ids_schema("Explicit photo ids to place on the sheet"),
                "columns": {"type": "integer", "description": "Grid columns (default 4, clamped 1..8)"},
                "cellSize": {"type": "integer", "description": "Cell edge in pixels (default 256, clamped 64..512)"},
                "format": {"type": "string", "enum": ["jpeg", "png"], "description": "Image encoding (default jpeg)"},
                "quality": {"type": "integer", "description": "JPEG quality 1..100 (default 82)"},
            }),
            &[],
        ),
        read_tool(
            "draft_open",
            "Open develop draft",
            "Clone a photo's develop settings into an independent draft. The catalog, view and history stay unchanged until `draft_commit`.",
            json!({"photoId": {"type": "integer", "description": "Photo whose develop settings to clone"}}),
            &["photoId"],
        ),
        read_tool(
            "draft_update",
            "Update develop draft",
            "Change controls or spots in an in-memory develop draft without touching the catalog. Returns `changedControls`.",
            json!({
                "draftId": {"type": "string"},
                "values": {
                    "type": "object",
                    "additionalProperties": {"type": "number"},
                    "description": "Develop control id to value, e.g. {\"light.exposure\": 0.5}"
                },
                "spots": {
                    "type": "array",
                    "items": {"type": "object", "additionalProperties": true},
                    "description": "Replacement spots list (Spot JSON objects)"
                },
                "reset": {"type": "boolean", "description": "Reset the draft to its opened settings first"},
            }),
            &["draftId"],
        ),
        read_tool(
            "draft_render",
            "Render develop draft",
            "Render an in-memory develop draft and return a native MCP image block plus `{draftId, photoId, width, height}` metadata without changing the catalog.",
            json!({
                "draftId": {"type": "string"},
                "size": {"type": "integer", "description": "Long edge in pixels (default 1024, clamped 64..4096)"},
                "format": {"type": "string", "enum": ["jpeg", "png"], "description": "Image encoding (default jpeg)"},
                "quality": {"type": "integer", "description": "JPEG quality 1..100 (default 85)"},
            }),
            &["draftId"],
        ),
        write_tool(
            "draft_commit",
            "Commit develop draft",
            "Commit a develop draft as one undoable catalog edit. A stale `expectedVersion` or a changed photo fails with a version conflict and writes nothing.",
            json!({
                "draftId": {"type": "string"},
                "label": {"type": "string", "description": "History label (default: Agent Draft)"},
                "expectedVersion": {"type": "string", "description": "Required photo version token (default: version when the draft opened)"},
            }),
            &["draftId"],
        ),
        read_tool(
            "draft_discard",
            "Discard develop draft",
            "Drop an in-memory develop draft without changing the catalog or history.",
            json!({"draftId": {"type": "string"}}),
            &["draftId"],
        ),
        read_tool(
            "tile_preview",
            "1:1 tile preview",
            "Render a sub-region of a photo or draft at up to 1:1 scale. Pass `rectNorm` or `rectPx` plus `photoId`, `draftId`, or the active photo. Returns a native MCP image block plus tile metadata including `tileId`, `versionToken`, `imageSize`, `regionPx`, `regionNorm` and `outputSize`.",
            json!({
                "photoId": {"type": "integer", "description": "Photo id (default: the active photo, or the draft's photo)"},
                "draftId": {"type": "string", "description": "Render the draft's in-memory settings instead of the catalog's"},
                "rectNorm": rect_schema("Normalized region [x, y, w, h] inside 0..=1"),
                "rectPx": rect_schema("Pixel region [x, y, w, h] in native output pixels"),
                "maxSize": {"type": "integer", "description": "Maximum output tile edge (default 1024, clamped 64..2048)"},
                "format": {"type": "string", "enum": ["png", "jpeg"], "description": "Image encoding (default png)"},
                "quality": {"type": "integer", "description": "JPEG quality 1..100 (default 92)"},
            }),
            &[],
        ),
        write_tool(
            "cross_tile_heal",
            "Cross-tile heal or clone",
            "Add a heal or clone spot to a photo or draft using a target from one preview tile and a source from another tile of the same photo and version.",
            json!({
                "targetTileId": {"type": "string"},
                "target": point_schema("Target point [x, y] inside the target tile"),
                "sourceTileId": {"type": "string"},
                "source": point_schema("Source point [x, y] inside the source tile"),
                "radius": {"type": "number", "description": "Spot radius as a fraction of the long edge (default 0.02)"},
                "feather": {"type": "number", "description": "Feather 0..100 (default 50)"},
                "opacity": {"type": "number", "description": "Opacity 0..100 (default 100)"},
                "mode": {"type": "string", "enum": ["heal", "clone"], "description": "Spot mode (default heal)"},
                "coordSpace": {"type": "string", "enum": ["norm", "px"], "description": "Coordinate space of target/source (default norm)"},
                "expectedVersion": {"type": "string", "description": "Reject a stale non-draft tile"},
            }),
            &["targetTileId", "target", "sourceTileId", "source"],
        ),
    ]
}

fn call_command(b: &mut dyn Backend, command: &str, args: &Value) -> Result<Value, String> {
    b.call("engine.execute", json!({"command": command, "params": args}))
}

fn text_result(b: &mut dyn Backend, command: &str, args: &Value) -> ToolResult {
    match call_command(b, command, args) {
        Ok(value) => ToolResult::json(value),
        Err(error) => ToolResult::error(error),
    }
}

fn take_string(object: &mut Map<String, Value>, key: &str) -> Option<String> {
    object.remove(key)?.as_str().map(str::to_string)
}

fn image_result(value: Value) -> ToolResult {
    let mut metadata = value;
    let Some(object) = metadata.as_object_mut() else {
        return ToolResult::error("agent image command returned a non-object result");
    };
    let mime = take_string(object, "mimeType");
    let data = take_string(object, "dataBase64");
    let (Some(mime), Some(data)) = (mime, data) else {
        return ToolResult::error("agent image command returned no `mimeType`/`dataBase64` pixels");
    };
    let text = serde_json::to_string_pretty(&metadata).unwrap_or_default();
    ToolResult {
        content: vec![json!({"type": "image", "data": data, "mimeType": mime}), json!({"type": "text", "text": text})],
        is_error: false,
        structured: Some(metadata),
    }
}

fn image_tool_result(b: &mut dyn Backend, command: &str, args: &Value) -> ToolResult {
    match call_command(b, command, args) {
        Ok(value) => image_result(value),
        Err(error) => ToolResult::error(error),
    }
}

/// Handle one of the Wave 4/5 agent helpers, if `name` names one.
pub(crate) fn call_tool(b: &mut dyn Backend, name: &str, args: &Value) -> Option<ToolResult> {
    Some(match name {
        "photo_versions" => text_result(b, "agent.version", args),
        "apply_batch" => text_result(b, "agent.applyBatch", args),
        "jobs_list" => text_result(b, "agent.jobs", args),
        "job_resume" => text_result(b, "agent.resumeJob", args),
        "browse_open" => text_result(b, "agent.browseOpen", args),
        "browse_page" => text_result(b, "agent.browsePage", args),
        "browse_close" => text_result(b, "agent.browseClose", args),
        "contact_sheet_page" => image_tool_result(b, "agent.contactSheet", args),
        "draft_open" => text_result(b, "agent.draftOpen", args),
        "draft_update" => text_result(b, "agent.draftUpdate", args),
        "draft_render" => image_tool_result(b, "agent.draftRender", args),
        "draft_commit" => text_result(b, "agent.draftCommit", args),
        "draft_discard" => text_result(b, "agent.draftDiscard", args),
        "tile_preview" => image_tool_result(b, "agent.tilePreview", args),
        "cross_tile_heal" => text_result(b, "agent.crossTileHeal", args),
        _ => return None,
    })
}
