//! File-locked, atomic JSON capture store and per-conversation auto-attach claiming.

use std::fs::{self, OpenOptions};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::Result;
use chrono::Local;
use fs2::FileExt;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::config::{captures_dir, lock_path, state_path};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PointCoords {
    pub x: u32,
    pub y: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct BoxRect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CaptureRecord {
    pub id: String,
    pub created_at: f64,
    pub created_iso: String,
    pub mode: String,   // "interactive" | "screen" | "point" | "area_in_context"
    pub source: String, // "hotkey" | "mcp" | "cli"
    pub image_path: String,
    pub width: u32,
    pub height: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_image_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_width: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_height: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub point: Option<PointCoords>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected_box: Option<BoxRect>,
    #[serde(default)]
    pub note: String,
    #[serde(default = "default_true")]
    pub auto_attach: bool,
    #[serde(default)]
    pub auto_attach_consumed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub consumed_by_conversation: Option<String>,
    #[serde(default)]
    pub viewed_count: u32,
}

fn default_true() -> bool {
    true
}

impl CaptureRecord {
    pub fn age_seconds(&self, now: Option<f64>) -> f64 {
        let t = now.unwrap_or_else(unix_now_f64);
        (t - self.created_at).max(0.0)
    }

    pub fn files_exist(&self) -> bool {
        Path::new(&self.image_path).is_file()
    }

    pub fn is_pending(&self) -> bool {
        self.auto_attach && !self.auto_attach_consumed
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct StoreState {
    version: u32,
    captures: Vec<CaptureRecord>,
}

impl Default for StoreState {
    fn default() -> Self {
        Self {
            version: 1,
            captures: Vec::new(),
        }
    }
}

pub fn unix_now_f64() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

pub fn local_iso_now() -> String {
    Local::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, false)
}

pub fn generate_capture_id() -> String {
    let ts = Local::now().format("%Y%m%d_%H%M%S");
    let raw = Uuid::new_v4().simple().to_string();
    format!("cap_{ts}_{}", &raw[..6])
}

pub fn allocate_capture_paths(capture_id: &str) -> Result<(PathBuf, PathBuf)> {
    let dir = captures_dir()?;
    Ok((
        dir.join(format!("{capture_id}.png")),
        dir.join(format!("{capture_id}_context.png")),
    ))
}

fn with_state_lock<T, F>(f: F) -> Result<T>
where
    F: FnOnce() -> Result<T>,
{
    let lpath = lock_path()?;
    if let Some(p) = lpath.parent() {
        fs::create_dir_all(p)?;
    }
    let file = OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .truncate(false)
        .open(&lpath)?;
    file.lock_exclusive()?;
    let res = f();
    let _ = file.unlock();
    res
}

fn read_state_unlocked() -> StoreState {
    let Ok(path) = state_path() else {
        return StoreState::default();
    };
    if !path.is_file() {
        return StoreState::default();
    }
    fs::read_to_string(&path)
        .ok()
        .and_then(|s| serde_json::from_str::<StoreState>(&s).ok())
        .unwrap_or_default()
}

fn write_state_unlocked(state: &StoreState) -> Result<()> {
    let path = state_path()?;
    if let Some(p) = path.parent() {
        fs::create_dir_all(p)?;
    }
    let tmp = path.with_extension("json.tmp");
    let serialized = serde_json::to_string_pretty(state)?;
    fs::write(&tmp, serialized)?;
    fs::rename(&tmp, &path)?;
    Ok(())
}

fn remove_capture_files(rec: &CaptureRecord) {
    let _ = fs::remove_file(&rec.image_path);
    if let Some(ctx) = &rec.context_image_path {
        let _ = fs::remove_file(ctx);
    }
}

pub fn add_capture(record: CaptureRecord, max_captures: usize) -> Result<CaptureRecord> {
    with_state_lock(|| {
        let mut state = read_state_unlocked();
        state.captures.insert(0, record.clone());
        let max_keep = max_captures.max(5);
        if state.captures.len() > max_keep {
            for old in state.captures.drain(max_keep..) {
                remove_capture_files(&old);
            }
        }
        write_state_unlocked(&state)?;
        Ok(record)
    })
}

pub fn list_captures(limit: usize, only_pending: bool) -> Result<Vec<CaptureRecord>> {
    with_state_lock(|| {
        let state = read_state_unlocked();
        let max_n = limit.max(1);
        let mut out = Vec::new();
        for c in state.captures {
            if !c.files_exist() {
                continue;
            }
            if only_pending && !c.is_pending() {
                continue;
            }
            out.push(c);
            if out.len() >= max_n {
                break;
            }
        }
        Ok(out)
    })
}

pub fn get_capture(capture_id: &str, mark_viewed: bool) -> Result<Option<CaptureRecord>> {
    with_state_lock(|| {
        let mut state = read_state_unlocked();
        let mut found = None;
        for c in &mut state.captures {
            if c.id == capture_id {
                if !c.files_exist() {
                    return Ok(None);
                }
                if mark_viewed {
                    c.viewed_count = c.viewed_count.saturating_add(1);
                    c.auto_attach_consumed = true;
                }
                found = Some(c.clone());
                break;
            }
        }
        if found.is_some() && mark_viewed {
            write_state_unlocked(&state)?;
        }
        Ok(found)
    })
}

pub fn get_latest_captures(
    count: usize,
    only_pending: bool,
    mark_viewed: bool,
) -> Result<Vec<CaptureRecord>> {
    let limit = count.clamp(1, 10);
    with_state_lock(|| {
        let mut state = read_state_unlocked();
        let mut selected = Vec::new();
        let mut modified = false;
        for c in &mut state.captures {
            if !c.files_exist() {
                continue;
            }
            if only_pending && !c.is_pending() {
                continue;
            }
            if mark_viewed {
                c.viewed_count = c.viewed_count.saturating_add(1);
                c.auto_attach_consumed = true;
                modified = true;
            }
            selected.push(c.clone());
            if selected.len() >= limit {
                break;
            }
        }
        if modified {
            write_state_unlocked(&state)?;
        }
        Ok(selected)
    })
}

/// Atomically claim all fresh unconsumed hotkey captures for PreInvocation injection.
/// Returns records in chronological order (oldest first).
pub fn claim_pending_for_conversation(
    conversation_id: &str,
    now: Option<f64>,
    ttl_seconds: u64,
) -> Result<Vec<CaptureRecord>> {
    let t = now.unwrap_or_else(unix_now_f64);
    with_state_lock(|| {
        let mut state = read_state_unlocked();
        let mut claimed = Vec::new();
        let mut modified = false;

        for c in &mut state.captures {
            if !c.auto_attach || c.auto_attach_consumed {
                continue;
            }
            if !c.files_exist() || c.age_seconds(Some(t)) > ttl_seconds as f64 {
                c.auto_attach_consumed = true;
                modified = true;
                continue;
            }
            c.auto_attach_consumed = true;
            c.consumed_by_conversation = Some(conversation_id.to_string());
            claimed.push(c.clone());
            modified = true;
        }

        if modified {
            write_state_unlocked(&state)?;
        }
        claimed.reverse();
        Ok(claimed)
    })
}

pub fn clear_captures(delete_files: bool) -> Result<usize> {
    with_state_lock(|| {
        let mut state = read_state_unlocked();
        let count = if delete_files {
            let n = state.captures.len();
            for c in &state.captures {
                remove_capture_files(c);
            }
            state.captures.clear();
            n
        } else {
            let mut n = 0;
            for c in &mut state.captures {
                if c.is_pending() {
                    c.auto_attach_consumed = true;
                    n += 1;
                }
            }
            n
        };
        write_state_unlocked(&state)?;
        Ok(count)
    })
}
