//! Native Antigravity PreInvocation lifecycle hook (`spotbeam hook`).
//!
//! Runs in a few milliseconds before each model invocation: checks for fresh,
//! unconsumed hotkey captures, atomically claims them for the current conversation,
//! and injects a systemMessage + inline UI badge instructing Antigravity to inspect them.

use std::io::{self, Read, Write};

use serde_json::{json, Value};

use crate::config::AppConfig;
use crate::store::{claim_pending_for_conversation, CaptureRecord};

fn format_age(seconds: f64) -> String {
    let s = seconds.round().max(0.0) as u64;
    if s < 60 {
        format!("{s}s ago")
    } else {
        format!("{}m {}s ago", s / 60, s % 60)
    }
}

pub fn build_hook_response(payload: &Value) -> Value {
    let conversation_id = payload
        .get("conversationId")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or("unknown");

    let cfg = AppConfig::load().unwrap_or_default();
    let claimed: Vec<CaptureRecord> = match claim_pending_for_conversation(
        conversation_id,
        None,
        cfg.capture.auto_attach_ttl_seconds,
    ) {
        Ok(v) => v,
        Err(_) => return json!({}),
    };

    if claimed.is_empty() {
        return json!({});
    }

    let mut lines = vec![format!(
        "[Spotbeam Screen Context] The user captured {} screenshot(s) via hotkey just before this message:",
        claimed.len()
    )];
    let mut badges = Vec::new();

    for rec in &claimed {
        let age = format_age(rec.age_seconds(None));
        let mut detail = format!(
            "- capture_id: `{}` | mode: `{}` | size: {}x{} | captured: {}",
            rec.id, rec.mode, rec.width, rec.height, age
        );
        if let Some(pt) = &rec.point {
            detail.push_str(&format!(" | pointed_at: ({}, {})", pt.x, pt.y));
        }
        if let Some(b) = &rec.selected_box {
            detail.push_str(&format!(
                " | region: ({},{} {}x{})",
                b.x, b.y, b.width, b.height
            ));
        }
        if !rec.note.is_empty() {
            detail.push_str(&format!(
                " | user_note: {}",
                serde_json::to_string(&rec.note).unwrap_or_else(|_| rec.note.clone())
            ));
        }
        detail.push_str(&format!(" | image_path: `{}`", rec.image_path));
        if let Some(ctx) = &rec.context_image_path {
            detail.push_str(&format!(" | context_image_path: `{ctx}`"));
        }
        lines.push(detail);

        let mut badge = format!(
            "`{}` ({}, {}×{}, {})",
            rec.id, rec.mode, rec.width, rec.height, age
        );
        if !rec.note.is_empty() {
            badge.push_str(&format!(" — *\"{}\"*", rec.note));
        }
        badges.push(badge);
    }

    let calls: Vec<String> = claimed
        .iter()
        .map(|r| format!("`get_capture(capture_id=\"{}\")`", r.id))
        .collect();

    lines.push(String::new());
    lines.push(format!(
        "IMPORTANT: Immediately call the Spotbeam MCP tool {} \
         (or `read_file` on `image_path` and `context_image_path` above if the MCP tool is unavailable) \
         BEFORE answering the user so you can visually inspect what they pointed to.",
        calls.join(", ")
    ));

    let user_md = format!("🎯 **Spotbeam context attached:** {}", badges.join("; "));

    json!({
        "injectSteps": [
            {
                "systemMessage": {
                    "systemMessage": lines.join("\n"),
                    "metadata": {
                        "user_markdown": user_md
                    }
                }
            }
        ]
    })
}

pub fn run_pre_invocation_hook() -> anyhow::Result<()> {
    let mut buf = String::new();
    io::stdin().read_to_string(&mut buf)?;
    let payload: Value = if buf.trim().is_empty() {
        json!({})
    } else {
        serde_json::from_str(buf.trim()).unwrap_or_else(|_| json!({}))
    };

    let out = build_hook_response(&payload);
    let mut stdout = io::stdout().lock();
    writeln!(stdout, "{out}")?;
    stdout.flush()?;
    Ok(())
}
