//! Pure-Rust MCP (Model Context Protocol) Stdio server for Spotbeam.
//!
//! Speaks newline-delimited JSON-RPC 2.0 over stdin/stdout (2024-11-05, 2025-03-26, 2025-06-18).

use std::collections::HashMap;
use std::env;
use std::fs;
use std::io::{self, BufRead, Write};
use std::path::Path;

use serde_json::{json, Value};

use crate::config::{config_file_path, normalize_hotkey_str, AppConfig};
use crate::hotkeys::{list_desktop_hotkeys, sync_hotkeys};
use crate::imaging::{encode_image_for_mcp, encode_thumbnail_data_url};
use crate::portal::CaptureError;
use crate::store::{
    clear_captures, context_state_revision, dismiss_capture, get_capture, get_context_snapshot,
    get_latest_captures, list_captures, requeue_capture, CaptureRecord,
};
use crate::workflows::{run_capture_workflow, run_point_workflow};

const SERVER_NAME: &str = "spotbeam";
const SERVER_VERSION: &str = env!("CARGO_PKG_VERSION");
const SUPPORTED_VERSIONS: &[&str] = &["2025-06-18", "2025-03-26", "2024-11-05"];
pub const PANEL_UI_URI: &str = "ui://spotbeam/context-panel.html";
pub const PANEL_UI_MIME_TYPE: &str = "text/html;profile=mcp-app";
const PANEL_HTML: &str = include_str!("../ui/dist/context-panel.html");

fn load_panel_html() -> String {
    if let Ok(path) = env::var("SPOTBEAM_APP_HTML") {
        let trimmed = path.trim();
        if !trimmed.is_empty() {
            if let Ok(contents) = fs::read_to_string(trimmed) {
                return contents;
            }
        }
    }
    PANEL_HTML.to_string()
}

fn tools_schema() -> Value {
    json!([
        {
            "name": "capture_screen",
            "description": "Capture a screenshot of the user's screen right now via the native desktop portal. Use when the user says 'look at my screen', 'on my screen', 'what's on my screen', or asks you to inspect what is currently visible.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "interactive": {
                        "type": "boolean",
                        "default": false,
                        "description": "If false, requests a direct full-screen capture. If true, opens the desktop selector so the user can choose a region, window, or monitor."
                    },
                    "max_dimension": {
                        "type": "integer",
                        "default": 1920,
                        "minimum": 256,
                        "maximum": 4096
                    }
                },
                "additionalProperties": false
            }
        },
        {
            "name": "capture_region_interactive",
            "description": "Prompt the user interactively to pick a region, window, or point to a spot on their screen right now. Set point_overlay=true to open Spotbeam's native Point & Highlight overlay (returning both a zoomed crop and an annotated context view).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "point_overlay": {
                        "type": "boolean",
                        "default": false,
                        "description": "If true, opens the native Point & Highlight overlay after capture so the user can click a spot or drag a box inside a window or screen."
                    },
                    "max_dimension": {
                        "type": "integer",
                        "default": 1920,
                        "minimum": 256,
                        "maximum": 4096
                    }
                },
                "additionalProperties": false
            }
        },
        {
            "name": "get_latest_capture",
            "description": "Retrieve the most recent hotkey-triggered or saved screen capture(s) without taking a new screenshot. Use when the user pressed a Spotbeam hotkey or refers to what they just pointed to.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "count": {
                        "type": "integer",
                        "default": 1,
                        "minimum": 1,
                        "maximum": 5
                    },
                    "only_pending": {
                        "type": "boolean",
                        "default": false
                    },
                    "include_context_image": {
                        "type": "boolean",
                        "default": true,
                        "description": "For point or area-in-context captures, also include the annotated full screen/window view showing where the user pointed."
                    },
                    "max_dimension": {
                        "type": "integer",
                        "default": 1920,
                        "minimum": 256,
                        "maximum": 4096
                    }
                },
                "additionalProperties": false
            }
        },
        {
            "name": "get_capture",
            "description": "Retrieve a specific screen capture by capture_id (for example, one announced by Spotbeam's automatic PreInvocation hook or list_captures).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "capture_id": {
                        "type": "string",
                        "description": "The capture ID (e.g., cap_20261129_064500_a1b2c3)."
                    },
                    "include_context_image": {
                        "type": "boolean",
                        "default": true
                    },
                    "max_dimension": {
                        "type": "integer",
                        "default": 1920,
                        "minimum": 256,
                        "maximum": 4096
                    }
                },
                "required": ["capture_id"],
                "additionalProperties": false
            }
        },
        {
            "name": "list_captures",
            "description": "List recent saved screen captures (IDs, timestamps, modes, dimensions, user notes, pending status) without returning image bytes.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "limit": {
                        "type": "integer",
                        "default": 10,
                        "minimum": 1,
                        "maximum": 30
                    },
                    "only_pending": {
                        "type": "boolean",
                        "default": false
                    }
                },
                "additionalProperties": false
            }
        },
        {
            "name": "clear_captures",
            "description": "Mark pending hotkey captures as acknowledged, or delete cached screenshot files when delete_files=true.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "delete_files": {
                        "type": "boolean",
                        "default": false
                    }
                },
                "additionalProperties": false
            }
        },
        {
            "name": "get_config",
            "description": "Read Spotbeam's current configuration, including configured hotkeys, config file path, and active desktop shortcuts.",
            "inputSchema": {
                "type": "object",
                "properties": {},
                "additionalProperties": false
            }
        },
        {
            "name": "configure_hotkeys",
            "description": "Update Spotbeam's configurable keyboard shortcuts (accepts human syntax like 'Super+Shift+S' or GNOME syntax '<Super><Shift>s'), persist to config.toml, and sync them to the desktop.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "quick_capture": {
                        "type": "string",
                        "description": "New shortcut for quick screen/window/region capture (e.g. 'Ctrl+Alt+S' or 'Super+Shift+S')."
                    },
                    "point_capture": {
                        "type": "string",
                        "description": "New shortcut for Point & Highlight capture (e.g. 'Ctrl+Alt+A' or 'Super+Shift+A')."
                    },
                    "point_quick_commit": {
                        "type": "boolean",
                        "description": "If true, clicking or dragging in the Point overlay attaches immediately on mouse release."
                    }
                },
                "additionalProperties": false
            }
        },
        {
            "name": "open_spotbeam_panel",
            "title": "Spotbeam",
            "description": "Open the live Spotbeam screen-context side panel in Antigravity. Watches for new hotkey captures and automatically surfaces a live context chip above the current chat box, with capture thumbnails and quick capture/clear controls.",
            "inputSchema": {
                "type": "object",
                "properties": {},
                "additionalProperties": false
            },
            "_meta": {
                "ui": {
                    "resourceUri": PANEL_UI_URI
                },
                "com.google.antigravity/ui": {
                    "entrypoints": [
                        {
                            "type": "aux_pane",
                            "title": "Spotbeam"
                        }
                    ]
                }
            }
        },
        {
            "name": "app_get_context_state",
            "description": "Spotbeam MCP App helper: poll pending and recent screen captures with a lightweight revision fingerprint so the side panel can immediately update the chat box context chip when new captures arrive.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "since_revision": {
                        "type": "string",
                        "description": "Previous revision token; if unchanged, returns {unchanged: true} without encoding thumbnails."
                    },
                    "include_thumbnails": {
                        "type": "boolean",
                        "default": true
                    },
                    "limit": {
                        "type": "integer",
                        "default": 8,
                        "minimum": 1,
                        "maximum": 20
                    }
                },
                "additionalProperties": false
            },
            "_meta": {
                "ui": {
                    "visibility": ["app"]
                }
            }
        },
        {
            "name": "app_dismiss_pending",
            "description": "Spotbeam MCP App helper: dismiss pending captures from the auto-attach queue or permanently delete one or all captures from disk, and return the updated context state.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "capture_id": {
                        "type": "string",
                        "description": "Optional specific capture ID to dismiss or delete; omit to clear all pending captures (or all history when delete_files is true)."
                    },
                    "delete_files": {
                        "type": "boolean",
                        "default": false,
                        "description": "When true, also remove the capture image files from disk and delete the record(s) from state.json."
                    }
                },
                "additionalProperties": false
            },
            "_meta": {
                "ui": {
                    "visibility": ["app"]
                }
            }
        },
        {
            "name": "app_trigger_capture",
            "description": "Spotbeam MCP App helper: launch an interactive Quick Capture or Point & Highlight capture and queue it as pending context for the current chat box.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "mode": {
                        "type": "string",
                        "enum": ["quick", "point"],
                        "default": "quick"
                    }
                },
                "additionalProperties": false
            },
            "_meta": {
                "ui": {
                    "visibility": ["app"]
                }
            }
        },
        {
            "name": "app_requeue_capture",
            "description": "Spotbeam MCP App helper: re-queue an existing capture as pending context for the next message.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "capture_id": {
                        "type": "string",
                        "description": "The capture ID to attach to the next message."
                    }
                },
                "required": ["capture_id"],
                "additionalProperties": false
            },
            "_meta": {
                "ui": {
                    "visibility": ["app"]
                }
            }
        }
    ])
}

fn format_record_metadata(rec: &CaptureRecord) -> Value {
    let mut meta = serde_json::Map::new();
    meta.insert("capture_id".into(), json!(rec.id));
    meta.insert("captured_at".into(), json!(rec.created_iso));
    meta.insert(
        "age_seconds".into(),
        json!((rec.age_seconds(None) * 10.0).round() / 10.0),
    );
    meta.insert("mode".into(), json!(rec.mode));
    meta.insert("source".into(), json!(rec.source));
    meta.insert("width".into(), json!(rec.width));
    meta.insert("height".into(), json!(rec.height));
    meta.insert("image_path".into(), json!(rec.image_path));
    meta.insert("pending_auto_attach".into(), json!(rec.is_pending()));
    if let Some(ctx) = &rec.context_image_path {
        meta.insert("context_image_path".into(), json!(ctx));
        meta.insert("context_width".into(), json!(rec.context_width));
        meta.insert("context_height".into(), json!(rec.context_height));
    }
    if let Some(pt) = &rec.point {
        meta.insert("pointed_pixel".into(), json!(pt));
    }
    if let Some(b) = &rec.selected_box {
        meta.insert("selected_box".into(), json!(b));
    }
    if !rec.points.is_empty() {
        meta.insert("numbered_points".into(), json!(rec.points));
    }
    if !rec.arrows.is_empty() {
        meta.insert("arrows".into(), json!(rec.arrows));
    }
    if !rec.freehand_strokes.is_empty() {
        meta.insert("freehand_strokes".into(), json!(rec.freehand_strokes));
    }
    if !rec.note.is_empty() {
        meta.insert("user_note".into(), json!(rec.note));
    }
    Value::Object(meta)
}

fn format_app_capture_item(
    rec: &CaptureRecord,
    is_pending: bool,
    thumbs: &mut HashMap<String, Option<String>>,
    include_thumbnails: bool,
) -> Value {
    let thumb = if include_thumbnails {
        thumbs
            .entry(rec.id.clone())
            .or_insert_with(|| encode_thumbnail_data_url(Path::new(&rec.image_path), 320).ok())
            .clone()
    } else {
        None
    };

    let mut obj = serde_json::Map::new();
    obj.insert("id".into(), json!(rec.id));
    obj.insert("mode".into(), json!(rec.mode));
    obj.insert("source".into(), json!(rec.source));
    obj.insert("width".into(), json!(rec.width));
    obj.insert("height".into(), json!(rec.height));
    obj.insert("created_iso".into(), json!(rec.created_iso));
    obj.insert(
        "age_seconds".into(),
        json!((rec.age_seconds(None) * 10.0).round() / 10.0),
    );
    obj.insert("note".into(), json!(rec.note));
    obj.insert("pending".into(), json!(is_pending));
    obj.insert(
        "has_context_image".into(),
        json!(rec.context_image_path.is_some()),
    );
    obj.insert(
        "resource_uri".into(),
        json!(format!("spotbeam://captures/{}", rec.id)),
    );
    if rec.context_image_path.is_some() {
        obj.insert(
            "context_resource_uri".into(),
            json!(format!("spotbeam://captures/{}/context", rec.id)),
        );
        if let Some(cw) = rec.context_width {
            obj.insert("context_width".into(), json!(cw));
        }
        if let Some(ch) = rec.context_height {
            obj.insert("context_height".into(), json!(ch));
        }
    }
    if let Some(pt) = &rec.point {
        obj.insert("point".into(), json!(pt));
    }
    if let Some(b) = &rec.selected_box {
        obj.insert("selected_box".into(), json!(b));
    }
    if !rec.points.is_empty() {
        obj.insert("points".into(), json!(rec.points));
    }
    if !rec.arrows.is_empty() {
        obj.insert("arrows".into(), json!(rec.arrows));
    }
    if !rec.freehand_strokes.is_empty() {
        obj.insert("freehand_strokes".into(), json!(rec.freehand_strokes));
    }
    if let Some(t) = thumb {
        obj.insert("thumbnail_data_url".into(), json!(t));
    }
    Value::Object(obj)
}

fn build_context_state_response(
    cfg: &AppConfig,
    include_thumbnails: bool,
    limit: usize,
) -> Result<(String, Value), (i32, String)> {
    let snap = get_context_snapshot(cfg.capture.auto_attach_ttl_seconds, limit)
        .map_err(|e| (-32603, format!("Store error: {e}")))?;

    let mut thumbs: HashMap<String, Option<String>> = HashMap::new();
    let pending_ids: std::collections::HashSet<&str> =
        snap.pending.iter().map(|r| r.id.as_str()).collect();

    let pending_json: Vec<Value> = snap
        .pending
        .iter()
        .map(|r| format_app_capture_item(r, true, &mut thumbs, include_thumbnails))
        .collect();
    let recent_json: Vec<Value> = snap
        .recent
        .iter()
        .map(|r| {
            let is_p = pending_ids.contains(r.id.as_str());
            format_app_capture_item(r, is_p, &mut thumbs, include_thumbnails)
        })
        .collect();

    let summary = if snap.pending.is_empty() {
        format!(
            "Spotbeam context monitor active (0 pending captures; {} recent). Hotkeys: Quick={}, Point={}.",
            snap.recent.len(),
            cfg.hotkeys.quick_capture,
            cfg.hotkeys.point_capture
        )
    } else {
        let ids: Vec<&str> = snap.pending.iter().map(|r| r.id.as_str()).collect();
        format!(
            "Spotbeam context monitor active ({} pending capture(s) queued for chat box: {}).",
            snap.pending.len(),
            ids.join(", ")
        )
    };

    let structured = json!({
        "unchanged": false,
        "revision": snap.revision,
        "pending_count": snap.pending.len(),
        "auto_attach_ttl_seconds": cfg.capture.auto_attach_ttl_seconds,
        "hotkeys": {
            "quick_capture": cfg.hotkeys.quick_capture,
            "point_capture": cfg.hotkeys.point_capture
        },
        "pending": pending_json,
        "recent": recent_json
    });

    Ok((summary, structured))
}

fn build_capture_content(
    rec: &CaptureRecord,
    include_context: bool,
    max_dimension: u32,
) -> anyhow::Result<Vec<Value>> {
    let mut content = Vec::new();
    let meta = format_record_metadata(rec);

    let mut lines = vec![format!(
        "Spotbeam Capture `{}` ({}, {}x{}, captured {})",
        rec.id, rec.mode, rec.width, rec.height, rec.created_iso
    )];
    if !rec.note.is_empty() {
        lines.push(format!("User note: {}", rec.note));
    }
    if let Some(pt) = &rec.point {
        lines.push(format!(
            "Pointed coordinates in full capture: ({}, {})",
            pt.x, pt.y
        ));
    }
    if let Some(b) = &rec.selected_box {
        lines.push(format!(
            "Selected region in full capture: x={}, y={}, {}x{}",
            b.x, b.y, b.width, b.height
        ));
    }
    lines.push(format!("Metadata: {meta}"));
    content.push(json!({ "type": "text", "text": lines.join("\n") }));

    let primary = encode_image_for_mcp(Path::new(&rec.image_path), max_dimension)?;
    if rec.context_image_path.is_some() && include_context {
        content.push(json!({
            "type": "text",
            "text": format!("Image 1 — Focused / cropped area ({}x{}):", primary.width, primary.height)
        }));
    }
    content.push(json!({
        "type": "image",
        "data": primary.base64_data,
        "mimeType": primary.mime_type
    }));

    if include_context {
        if let Some(ctx_path) = &rec.context_image_path {
            if let Ok(ctx_img) = encode_image_for_mcp(Path::new(ctx_path), max_dimension) {
                content.push(json!({
                    "type": "text",
                    "text": format!(
                        "Image 2 — Full window/screen context with highlighted area ({}x{}):",
                        ctx_img.width, ctx_img.height
                    )
                }));
                content.push(json!({
                    "type": "image",
                    "data": ctx_img.base64_data,
                    "mimeType": ctx_img.mime_type
                }));
            }
        }
    }

    Ok(content)
}

fn handle_tool_call(name: &str, args: &Value) -> Result<Value, (i32, String)> {
    let cfg = AppConfig::load().map_err(|e| (-32603, format!("Config error: {e}")))?;
    let default_max_dim = cfg.capture.max_dimension;

    match name {
        "capture_screen" => {
            let interactive = args
                .get("interactive")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let max_dim = args
                .get("max_dimension")
                .and_then(Value::as_u64)
                .map(|v| v as u32)
                .unwrap_or(default_max_dim);
            match run_capture_workflow(&cfg, interactive, "mcp", false, "", false) {
                Ok(rec) => {
                    let content = build_capture_content(&rec, true, max_dim)
                        .map_err(|e| (-32603, format!("Failed to encode image: {e}")))?;
                    Ok(json!({ "content": content, "isError": false }))
                }
                Err(CaptureError::Cancelled) => Ok(json!({
                    "content": [{ "type": "text", "text": "Screen capture was cancelled by the user." }],
                    "isError": false
                })),
                Err(CaptureError::Failed(msg)) => Ok(json!({
                    "content": [{ "type": "text", "text": format!("Failed to capture screen: {msg}") }],
                    "isError": true
                })),
            }
        }
        "capture_region_interactive" => {
            let point_overlay = args
                .get("point_overlay")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let max_dim = args
                .get("max_dimension")
                .and_then(Value::as_u64)
                .map(|v| v as u32)
                .unwrap_or(default_max_dim);
            let res = if point_overlay {
                run_point_workflow(
                    &cfg,
                    true,
                    cfg.hotkeys.point_quick_commit,
                    "mcp",
                    false,
                    false,
                )
            } else {
                run_capture_workflow(&cfg, true, "mcp", false, "", false)
            };
            match res {
                Ok(rec) => {
                    let content = build_capture_content(&rec, true, max_dim)
                        .map_err(|e| (-32603, format!("Failed to encode image: {e}")))?;
                    Ok(json!({ "content": content, "isError": false }))
                }
                Err(CaptureError::Cancelled) => Ok(json!({
                    "content": [{ "type": "text", "text": "Interactive region selection was cancelled by the user." }],
                    "isError": false
                })),
                Err(CaptureError::Failed(msg)) => Ok(json!({
                    "content": [{ "type": "text", "text": format!("Interactive capture failed: {msg}") }],
                    "isError": true
                })),
            }
        }
        "get_latest_capture" => {
            let count = args
                .get("count")
                .and_then(Value::as_u64)
                .map(|v| v.clamp(1, 5) as usize)
                .unwrap_or(1);
            let only_pending = args
                .get("only_pending")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let include_ctx = args
                .get("include_context_image")
                .and_then(Value::as_bool)
                .unwrap_or(true);
            let max_dim = args
                .get("max_dimension")
                .and_then(Value::as_u64)
                .map(|v| v as u32)
                .unwrap_or(default_max_dim);
            let records = get_latest_captures(count, only_pending, true)
                .map_err(|e| (-32603, format!("Store error: {e}")))?;
            if records.is_empty() {
                let msg = if only_pending {
                    "No pending hotkey screen captures found."
                } else {
                    "No saved screen captures found yet. Press a Spotbeam hotkey or call capture_screen."
                };
                return Ok(json!({
                    "content": [{ "type": "text", "text": msg }],
                    "isError": false
                }));
            }
            let mut content = Vec::new();
            for rec in &records {
                let mut part = build_capture_content(rec, include_ctx, max_dim)
                    .map_err(|e| (-32603, format!("Encode error: {e}")))?;
                content.append(&mut part);
            }
            Ok(json!({ "content": content, "isError": false }))
        }
        "get_capture" => {
            let cap_id = args
                .get("capture_id")
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or("");
            if cap_id.is_empty() {
                return Ok(json!({
                    "content": [{ "type": "text", "text": "capture_id is required." }],
                    "isError": true
                }));
            }
            let include_ctx = args
                .get("include_context_image")
                .and_then(Value::as_bool)
                .unwrap_or(true);
            let max_dim = args
                .get("max_dimension")
                .and_then(Value::as_u64)
                .map(|v| v as u32)
                .unwrap_or(default_max_dim);
            let rec =
                get_capture(cap_id, true).map_err(|e| (-32603, format!("Store error: {e}")))?;
            let Some(rec) = rec else {
                return Ok(json!({
                    "content": [{ "type": "text", "text": format!("Capture '{cap_id}' was not found on disk.") }],
                    "isError": true
                }));
            };
            let content = build_capture_content(&rec, include_ctx, max_dim)
                .map_err(|e| (-32603, format!("Encode error: {e}")))?;
            Ok(json!({ "content": content, "isError": false }))
        }
        "list_captures" => {
            let limit = args
                .get("limit")
                .and_then(Value::as_u64)
                .map(|v| v.clamp(1, 30) as usize)
                .unwrap_or(10);
            let only_pending = args
                .get("only_pending")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let records = list_captures(limit, only_pending)
                .map_err(|e| (-32603, format!("Store error: {e}")))?;
            let payload: Vec<Value> = records.iter().map(format_record_metadata).collect();
            let text = serde_json::to_string_pretty(&json!({ "captures": payload }))
                .unwrap_or_else(|_| "{}".to_string());
            Ok(json!({
                "content": [{ "type": "text", "text": text }],
                "isError": false
            }))
        }
        "clear_captures" => {
            let delete_files = args
                .get("delete_files")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let n =
                clear_captures(delete_files).map_err(|e| (-32603, format!("Store error: {e}")))?;
            let action = if delete_files {
                "Deleted"
            } else {
                "Acknowledged"
            };
            Ok(json!({
                "content": [{ "type": "text", "text": format!("{action} {n} capture(s).") }],
                "isError": false
            }))
        }
        "get_config" => {
            let path = config_file_path()
                .map(|p| p.display().to_string())
                .unwrap_or_default();
            let active_hotkeys = list_desktop_hotkeys().ok();
            let text = serde_json::to_string_pretty(&json!({
                "config_path": path,
                "config": cfg,
                "active_desktop_hotkeys": active_hotkeys,
            }))
            .unwrap_or_else(|_| "{}".to_string());
            Ok(json!({
                "content": [{ "type": "text", "text": text }],
                "isError": false
            }))
        }
        "configure_hotkeys" => {
            let mut updated = cfg;
            if let Some(q) = args.get("quick_capture").and_then(Value::as_str) {
                updated.hotkeys.quick_capture = normalize_hotkey_str(q)
                    .map_err(|e| (-32602, format!("Invalid quick_capture hotkey: {e}")))?;
            }
            if let Some(p) = args.get("point_capture").and_then(Value::as_str) {
                updated.hotkeys.point_capture = normalize_hotkey_str(p)
                    .map_err(|e| (-32602, format!("Invalid point_capture hotkey: {e}")))?;
            }
            if let Some(qc) = args.get("point_quick_commit").and_then(Value::as_bool) {
                updated.hotkeys.point_quick_commit = qc;
            }
            let saved_path = updated
                .save()
                .map_err(|e| (-32603, format!("Failed to save config: {e}")))?;
            let bin_path = env::current_exe()
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_else(|_| "spotbeam".to_string());
            let sync_report = sync_hotkeys(&updated, &bin_path).ok();
            let text = serde_json::to_string_pretty(&json!({
                "saved_to": saved_path.display().to_string(),
                "hotkeys": updated.hotkeys,
                "desktop_sync": sync_report,
            }))
            .unwrap_or_else(|_| "{}".to_string());
            Ok(json!({
                "content": [{ "type": "text", "text": text }],
                "isError": false
            }))
        }
        "open_spotbeam_panel" => {
            let (summary, structured) = build_context_state_response(&cfg, true, 8)?;
            Ok(json!({
                "content": [{ "type": "text", "text": summary }],
                "structuredContent": structured,
                "isError": false
            }))
        }
        "app_get_context_state" => {
            let since = args
                .get("since_revision")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty());
            let include_thumbs = args
                .get("include_thumbnails")
                .and_then(Value::as_bool)
                .unwrap_or(true);
            let limit = args
                .get("limit")
                .and_then(Value::as_u64)
                .map(|v| v.clamp(1, 20) as usize)
                .unwrap_or(8);

            if let Some(prev_rev) = since {
                let current_rev = context_state_revision(cfg.capture.auto_attach_ttl_seconds)
                    .map_err(|e| (-32603, format!("Store error: {e}")))?;
                if current_rev == prev_rev {
                    return Ok(json!({
                        "content": [{ "type": "text", "text": "Unchanged." }],
                        "structuredContent": {
                            "unchanged": true,
                            "revision": current_rev
                        },
                        "isError": false
                    }));
                }
            }

            let (summary, structured) = build_context_state_response(&cfg, include_thumbs, limit)?;
            Ok(json!({
                "content": [{ "type": "text", "text": summary }],
                "structuredContent": structured,
                "isError": false
            }))
        }
        "app_dismiss_pending" => {
            let cap_id = args.get("capture_id").and_then(Value::as_str);
            let delete_files = args
                .get("delete_files")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let dismissed = dismiss_capture(cap_id, delete_files)
                .map_err(|e| (-32603, format!("Store error: {e}")))?;
            let (_, structured) = build_context_state_response(&cfg, true, 8)?;
            let verb = if delete_files { "Deleted" } else { "Dismissed" };
            Ok(json!({
                "content": [{ "type": "text", "text": format!("{verb} {dismissed} capture(s).") }],
                "structuredContent": structured,
                "isError": false
            }))
        }
        "app_trigger_capture" => {
            let mode = args.get("mode").and_then(Value::as_str).unwrap_or("quick");
            let res = if mode == "point" {
                run_point_workflow(
                    &cfg,
                    true,
                    cfg.hotkeys.point_quick_commit,
                    "panel",
                    true,
                    false,
                )
            } else {
                run_capture_workflow(&cfg, true, "panel", true, "", false)
            };
            match res {
                Ok(_) => {
                    let (summary, structured) = build_context_state_response(&cfg, true, 8)?;
                    Ok(json!({
                        "content": [{ "type": "text", "text": summary }],
                        "structuredContent": structured,
                        "isError": false
                    }))
                }
                Err(CaptureError::Cancelled) => {
                    let (_, structured) = build_context_state_response(&cfg, true, 8)?;
                    Ok(json!({
                        "content": [{ "type": "text", "text": "Capture was cancelled by the user." }],
                        "structuredContent": structured,
                        "isError": false
                    }))
                }
                Err(CaptureError::Failed(msg)) => Ok(json!({
                    "content": [{ "type": "text", "text": format!("Capture failed: {msg}") }],
                    "isError": true
                })),
            }
        }
        "app_requeue_capture" => {
            let cap_id = args
                .get("capture_id")
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or("");
            if cap_id.is_empty() {
                return Ok(json!({
                    "content": [{ "type": "text", "text": "capture_id is required." }],
                    "isError": true
                }));
            }
            let ok = requeue_capture(cap_id).map_err(|e| (-32603, format!("Store error: {e}")))?;
            if !ok {
                return Ok(json!({
                    "content": [{ "type": "text", "text": format!("Capture '{cap_id}' was not found on disk.") }],
                    "isError": true
                }));
            }
            let (summary, structured) = build_context_state_response(&cfg, true, 8)?;
            Ok(json!({
                "content": [{ "type": "text", "text": summary }],
                "structuredContent": structured,
                "isError": false
            }))
        }
        other => Err((-32602, format!("Unknown tool: {other}"))),
    }
}

fn handle_resources_list() -> Result<Value, (i32, String)> {
    let records = list_captures(10, false).map_err(|e| (-32603, e.to_string()))?;
    let mut resources = vec![
        json!({
            "uri": PANEL_UI_URI,
            "name": "Spotbeam Context Panel",
            "description": "Live side panel that watches for Spotbeam captures and displays a context chip in the current Antigravity chat box.",
            "mimeType": PANEL_UI_MIME_TYPE,
            "_meta": {
                "ui": {
                    "prefersBorder": false
                }
            }
        }),
        json!({
            "uri": "spotbeam://captures/latest",
            "name": "Latest Screen Capture",
            "description": "Most recent hotkey or on-demand Spotbeam screen capture image.",
            "mimeType": "image/png"
        }),
    ];
    for rec in records {
        let mut desc = format!(
            "{} {}x{} at {}",
            rec.mode, rec.width, rec.height, rec.created_iso
        );
        if !rec.note.is_empty() {
            desc.push_str(&format!(" — {}", rec.note));
        }
        resources.push(json!({
            "uri": format!("spotbeam://captures/{}", rec.id),
            "name": format!("Capture {}", rec.id),
            "description": desc,
            "mimeType": "image/png"
        }));
        if rec.context_image_path.is_some() {
            resources.push(json!({
                "uri": format!("spotbeam://captures/{}/context", rec.id),
                "name": format!("Capture {} (Context)", rec.id),
                "description": format!("Annotated full window/screen context for {}", rec.id),
                "mimeType": "image/png"
            }));
        }
    }
    Ok(json!({ "resources": resources }))
}

fn handle_resources_read(uri: &str) -> Result<Value, (i32, String)> {
    if uri == PANEL_UI_URI {
        return Ok(json!({
            "contents": [{
                "uri": PANEL_UI_URI,
                "mimeType": PANEL_UI_MIME_TYPE,
                "text": load_panel_html(),
                "_meta": {
                    "ui": {
                        "prefersBorder": false
                    }
                }
            }]
        }));
    }

    let cfg = AppConfig::load().unwrap_or_default();
    let (img_path, _rec) = if uri == "spotbeam://captures/latest" {
        let recs = get_latest_captures(1, false, true).map_err(|e| (-32603, e.to_string()))?;
        let r = recs
            .into_iter()
            .next()
            .ok_or_else(|| (-32002, "No captures available.".to_string()))?;
        (r.image_path.clone(), r)
    } else if let Some(rest) = uri.strip_prefix("spotbeam://captures/") {
        if let Some(cap_id) = rest.strip_suffix("/context") {
            let r = get_capture(cap_id, true)
                .map_err(|e| (-32603, e.to_string()))?
                .ok_or_else(|| (-32002, format!("Capture not found: {cap_id}")))?;
            let ctx = r
                .context_image_path
                .clone()
                .ok_or_else(|| (-32002, format!("Capture {cap_id} has no context image.")))?;
            (ctx, r)
        } else {
            let r = get_capture(rest, true)
                .map_err(|e| (-32603, e.to_string()))?
                .ok_or_else(|| (-32002, format!("Capture not found: {rest}")))?;
            (r.image_path.clone(), r)
        }
    } else {
        return Err((-32002, format!("Unknown resource URI: {uri}")));
    };

    let enc = encode_image_for_mcp(Path::new(&img_path), cfg.capture.max_dimension)
        .map_err(|e| (-32603, format!("Failed to encode resource: {e}")))?;
    Ok(json!({
        "contents": [{
            "uri": uri,
            "mimeType": enc.mime_type,
            "blob": enc.base64_data
        }]
    }))
}

pub fn handle_jsonrpc_message(msg: &Value) -> Option<Value> {
    let id = msg.get("id")?.clone();
    let method = msg.get("method").and_then(Value::as_str).unwrap_or("");
    let params = msg.get("params").cloned().unwrap_or_else(|| json!({}));

    let result: Result<Value, (i32, String)> = match method {
        "initialize" => {
            let client_ver = params
                .get("protocolVersion")
                .and_then(Value::as_str)
                .unwrap_or("");
            let chosen = if SUPPORTED_VERSIONS.contains(&client_ver) {
                client_ver
            } else {
                SUPPORTED_VERSIONS[0]
            };
            Ok(json!({
                "protocolVersion": chosen,
                "capabilities": {
                    "tools": { "listChanged": false },
                    "resources": { "subscribe": false, "listChanged": false }
                },
                "serverInfo": {
                    "name": SERVER_NAME,
                    "version": SERVER_VERSION
                },
                "instructions": "Use capture_screen when the user asks you to look at their screen. Use get_capture or get_latest_capture when the user pressed a Spotbeam hotkey or when Spotbeam's PreInvocation hook or attached context chip announces a capture_id. Use open_spotbeam_panel to open the live Spotbeam side panel that watches for captures and shows a context chip in the current chat box. Use configure_hotkeys when the user wants to customize their Spotbeam keyboard shortcuts."
            }))
        }
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({ "tools": tools_schema() })),
        "tools/call" => {
            let tool_name = params.get("name").and_then(Value::as_str).unwrap_or("");
            let tool_args = params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            handle_tool_call(tool_name, &tool_args)
        }
        "resources/list" => handle_resources_list(),
        "resources/read" => {
            let uri = params.get("uri").and_then(Value::as_str).unwrap_or("");
            handle_resources_read(uri)
        }
        "prompts/list" => Ok(json!({ "prompts": [] })),
        other => Err((-32601, format!("Method not found: {other}"))),
    };

    Some(match result {
        Ok(res) => json!({ "jsonrpc": "2.0", "id": id, "result": res }),
        Err((code, message)) => json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": { "code": code, "message": message }
        }),
    })
}

pub fn run_stdio_server() -> anyhow::Result<()> {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut out = io::BufWriter::new(stdout.lock());

    for line_res in stdin.lock().lines() {
        let line = line_res?;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let parsed: Value = match serde_json::from_str(trimmed) {
            Ok(v) => v,
            Err(err) => {
                let resp = json!({
                    "jsonrpc": "2.0",
                    "id": null,
                    "error": { "code": -32700, "message": format!("Parse error: {err}") }
                });
                writeln!(out, "{resp}")?;
                out.flush()?;
                continue;
            }
        };
        if !parsed.is_object() {
            continue;
        }
        if let Some(resp) = handle_jsonrpc_message(&parsed) {
            writeln!(out, "{resp}")?;
            out.flush()?;
        }
    }
    Ok(())
}
