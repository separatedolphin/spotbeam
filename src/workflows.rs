//! High-level capture and point-and-highlight workflows shared by CLI/hotkeys and MCP tools.

use std::fs;

use tempfile::TempDir;

use crate::config::AppConfig;
use crate::imaging::{
    get_image_size, prepare_annotated_capture, prepare_box_capture, prepare_point_capture,
    AnnotationSet,
};
use crate::notify::send_notification;
use crate::overlay::{run_point_overlay, SelectionMode};
use crate::portal::{capture_screenshot, CaptureError};
use crate::store::{
    add_capture, allocate_capture_paths, generate_capture_id, local_iso_now, unix_now_f64,
    ArrowAnnotation, BoxRect, CaptureRecord, FreehandStroke, NumberedPoint, PointCoords,
};

pub fn run_capture_workflow(
    cfg: &AppConfig,
    interactive: bool,
    source: &str,
    auto_attach: bool,
    note: &str,
    notify: bool,
) -> Result<CaptureRecord, CaptureError> {
    let cap_id = generate_capture_id();
    let (primary_path, _) = allocate_capture_paths(&cap_id)
        .map_err(|e| CaptureError::Failed(format!("Failed to allocate capture path: {e}")))?;

    capture_screenshot(&primary_path, interactive, cfg.capture.keep_portal_copy)?;

    let (w, h) = get_image_size(&primary_path)
        .map_err(|e| CaptureError::Failed(format!("Failed to read captured PNG: {e}")))?;
    let rec = CaptureRecord {
        id: cap_id,
        created_at: unix_now_f64(),
        created_iso: local_iso_now(),
        mode: if interactive { "interactive" } else { "screen" }.to_string(),
        source: source.to_string(),
        image_path: primary_path.to_string_lossy().to_string(),
        width: w,
        height: h,
        context_image_path: None,
        context_width: None,
        context_height: None,
        point: None,
        selected_box: None,
        points: Vec::new(),
        arrows: Vec::new(),
        freehand_strokes: Vec::new(),
        note: note.trim().to_string(),
        auto_attach,
        auto_attach_consumed: false,
        queued_at: None,
        consumed_by_conversation: None,
        viewed_count: 0,
    };

    add_capture(rec.clone(), cfg.capture.max_captures)
        .map_err(|e| CaptureError::Failed(format!("Failed to save capture metadata: {e}")))?;

    if notify && cfg.capture.notify {
        send_notification(
            "Beamed to Antigravity",
            &format!("{w}×{h} ready — ask about it in Antigravity!"),
            Some(&primary_path),
            3500,
        );
    }
    Ok(rec)
}

pub fn run_point_workflow(
    cfg: &AppConfig,
    interactive_source: bool,
    quick_commit: bool,
    source: &str,
    auto_attach: bool,
    notify: bool,
) -> Result<CaptureRecord, CaptureError> {
    let cap_id = generate_capture_id();
    let (primary_path, context_path) = allocate_capture_paths(&cap_id)
        .map_err(|e| CaptureError::Failed(format!("Failed to allocate capture paths: {e}")))?;

    let tmpdir = TempDir::new()
        .map_err(|e| CaptureError::Failed(format!("Failed to create temp dir: {e}")))?;
    let raw_path = tmpdir.path().join("raw.png");

    capture_screenshot(&raw_path, interactive_source, cfg.capture.keep_portal_copy)?;

    let selection = run_point_overlay(
        &raw_path,
        cfg.capture.point_crop_width,
        cfg.capture.point_crop_height,
        quick_commit,
    )
    .map_err(|e| CaptureError::Failed(format!("Overlay failed: {e}")))?;

    if selection.cancelled {
        return Err(CaptureError::Cancelled);
    }

    let now = unix_now_f64();
    let created_iso = local_iso_now();

    let (rec, notif_body) = match (selection.mode, selection.point, selection.selected_box) {
        (SelectionMode::Annotated, _, sel_box) => {
            let numbered_points: Vec<NumberedPoint> = selection
                .points
                .iter()
                .enumerate()
                .map(|(i, &(x, y))| NumberedPoint {
                    index: (i + 1) as u32,
                    x,
                    y,
                })
                .collect();
            let arrows: Vec<ArrowAnnotation> = selection
                .arrows
                .iter()
                .map(|&(x1, y1, x2, y2)| ArrowAnnotation { x1, y1, x2, y2 })
                .collect();
            let freehand_strokes: Vec<FreehandStroke> = selection
                .freehand_strokes
                .iter()
                .map(|pts| FreehandStroke {
                    points: pts.iter().map(|&(x, y)| PointCoords { x, y }).collect(),
                })
                .collect();

            let annotations = AnnotationSet {
                points: &numbered_points,
                selected_box: sel_box,
                arrows: &arrows,
                freehand_strokes: &freehand_strokes,
            };
            let m = prepare_annotated_capture(
                &raw_path,
                &annotations,
                &primary_path,
                &context_path,
                cfg.capture.point_crop_width,
                cfg.capture.point_crop_height,
            )
            .map_err(|e| {
                CaptureError::Failed(format!("Failed to render annotated capture: {e}"))
            })?;

            let mut summary_parts = Vec::new();
            if !numbered_points.is_empty() {
                summary_parts.push(format!("{} point(s)", numbered_points.len()));
            }
            if !arrows.is_empty() {
                summary_parts.push(format!("{} arrow(s)", arrows.len()));
            }
            if !freehand_strokes.is_empty() {
                summary_parts.push(format!("{} stroke(s)", freehand_strokes.len()));
            }
            let body = format!(
                "Annotated capture ({}) + context ready for Antigravity",
                summary_parts.join(", ")
            );
            let rec = CaptureRecord {
                id: cap_id,
                created_at: now,
                created_iso,
                mode: "annotated".to_string(),
                source: source.to_string(),
                image_path: primary_path.to_string_lossy().to_string(),
                width: m.crop_width,
                height: m.crop_height,
                context_image_path: Some(context_path.to_string_lossy().to_string()),
                context_width: Some(m.context_width),
                context_height: Some(m.context_height),
                point: numbered_points
                    .first()
                    .map(|p| PointCoords { x: p.x, y: p.y }),
                selected_box: Some(BoxRect {
                    x: m.crop_x,
                    y: m.crop_y,
                    width: m.crop_width,
                    height: m.crop_height,
                }),
                points: numbered_points,
                arrows,
                freehand_strokes,
                note: selection.note,
                auto_attach,
                auto_attach_consumed: false,
                queued_at: None,
                consumed_by_conversation: None,
                viewed_count: 0,
            };
            (rec, body)
        }
        (SelectionMode::Point, Some((px, py)), _) => {
            let m = prepare_point_capture(
                &raw_path,
                px,
                py,
                &primary_path,
                &context_path,
                cfg.capture.point_crop_width,
                cfg.capture.point_crop_height,
            )
            .map_err(|e| CaptureError::Failed(format!("Failed to render point capture: {e}")))?;
            let rec = CaptureRecord {
                id: cap_id,
                created_at: now,
                created_iso,
                mode: "point".to_string(),
                source: source.to_string(),
                image_path: primary_path.to_string_lossy().to_string(),
                width: m.crop_width,
                height: m.crop_height,
                context_image_path: Some(context_path.to_string_lossy().to_string()),
                context_width: Some(m.context_width),
                context_height: Some(m.context_height),
                point: Some(PointCoords {
                    x: m.point_x,
                    y: m.point_y,
                }),
                selected_box: Some(BoxRect {
                    x: m.crop_x,
                    y: m.crop_y,
                    width: m.crop_width,
                    height: m.crop_height,
                }),
                points: Vec::new(),
                arrows: Vec::new(),
                freehand_strokes: Vec::new(),
                note: selection.note,
                auto_attach,
                auto_attach_consumed: false,
                queued_at: None,
                consumed_by_conversation: None,
                viewed_count: 0,
            };
            let body = format!(
                "Point ({}, {}) + context ready for Antigravity",
                m.point_x, m.point_y
            );
            (rec, body)
        }
        (SelectionMode::Box, _, Some((x1, y1, x2, y2))) => {
            let m = prepare_box_capture(&raw_path, x1, y1, x2, y2, &primary_path, &context_path)
                .map_err(|e| CaptureError::Failed(format!("Failed to render box capture: {e}")))?;
            let rec = CaptureRecord {
                id: cap_id,
                created_at: now,
                created_iso,
                mode: "area_in_context".to_string(),
                source: source.to_string(),
                image_path: primary_path.to_string_lossy().to_string(),
                width: m.box_width,
                height: m.box_height,
                context_image_path: Some(context_path.to_string_lossy().to_string()),
                context_width: Some(m.context_width),
                context_height: Some(m.context_height),
                point: None,
                selected_box: Some(BoxRect {
                    x: m.box_x,
                    y: m.box_y,
                    width: m.box_width,
                    height: m.box_height,
                }),
                points: Vec::new(),
                arrows: Vec::new(),
                freehand_strokes: Vec::new(),
                note: selection.note,
                auto_attach,
                auto_attach_consumed: false,
                queued_at: None,
                consumed_by_conversation: None,
                viewed_count: 0,
            };
            let body = format!(
                "Region {}×{} + context ready for Antigravity",
                m.box_width, m.box_height
            );
            (rec, body)
        }
        _ => {
            fs::copy(&raw_path, &primary_path)
                .map_err(|e| CaptureError::Failed(format!("Failed to save capture: {e}")))?;
            let (w, h) = get_image_size(&primary_path)
                .map_err(|e| CaptureError::Failed(format!("Failed to read capture size: {e}")))?;
            let rec = CaptureRecord {
                id: cap_id,
                created_at: now,
                created_iso,
                mode: if interactive_source {
                    "interactive"
                } else {
                    "screen"
                }
                .to_string(),
                source: source.to_string(),
                image_path: primary_path.to_string_lossy().to_string(),
                width: w,
                height: h,
                context_image_path: None,
                context_width: None,
                context_height: None,
                point: None,
                selected_box: None,
                points: Vec::new(),
                arrows: Vec::new(),
                freehand_strokes: Vec::new(),
                note: selection.note,
                auto_attach,
                auto_attach_consumed: false,
                queued_at: None,
                consumed_by_conversation: None,
                viewed_count: 0,
            };
            let body = format!("{w}×{h} capture ready for Antigravity");
            (rec, body)
        }
    };

    add_capture(rec.clone(), cfg.capture.max_captures)
        .map_err(|e| CaptureError::Failed(format!("Failed to persist capture: {e}")))?;

    if notify && cfg.capture.notify {
        let full_body = if rec.note.is_empty() {
            notif_body
        } else {
            format!("{notif_body}\nNote: {}", rec.note)
        };
        send_notification(
            "Spotbeam Context Attached",
            &full_body,
            Some(&primary_path),
            3500,
        );
    }

    Ok(rec)
}
