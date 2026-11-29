//! Configurable desktop hotkey synchronization (GNOME gsettings + Hyprland/Sway snippets).

use std::env;
use std::process::Command;

use anyhow::{bail, Context, Result};
use serde::Serialize;

use crate::config::{parse_hotkey, AppConfig};

const MEDIA_KEYS_SCHEMA: &str = "org.gnome.settings-daemon.plugins.media-keys";
const CUSTOM_KEY_SCHEMA: &str = "org.gnome.settings-daemon.plugins.media-keys.custom-keybinding";
const BASE_PATH: &str = "/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings";

pub const QUICK_SLOT: &str =
    "/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/spotbeam-capture/";
pub const POINT_SLOT: &str =
    "/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/spotbeam-point/";

#[derive(Debug, Clone, Serialize)]
pub struct InstalledHotkey {
    pub slot: String,
    pub name: String,
    pub command: String,
    pub binding: String,
    pub human_binding: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct HotkeySyncReport {
    pub desktop: String,
    pub applied_backend: String,
    pub installed: Vec<InstalledHotkey>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub manual_instructions: Option<String>,
}

fn run_gsettings(args: &[&str]) -> Result<String> {
    let out = Command::new("gsettings")
        .args(args)
        .output()
        .with_context(|| format!("Failed to execute `gsettings {}`", args.join(" ")))?;
    if !out.status.success() {
        bail!(
            "gsettings {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

pub fn parse_gvariant_str_list(raw: &str) -> Vec<String> {
    let trimmed = raw.trim().strip_prefix("@as ").unwrap_or(raw.trim()).trim();
    if trimmed == "[]" || trimmed.is_empty() {
        return Vec::new();
    }
    let inner = trimmed
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(trimmed);

    inner
        .split(',')
        .map(|item| item.trim().trim_matches('\'').trim_matches('"').to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

pub fn format_gvariant_str_list(items: &[String]) -> String {
    if items.is_empty() {
        return "[]".to_string();
    }
    let inner: Vec<String> = items
        .iter()
        .map(|s| format!("'{}'", s.replace('\'', "\\'")))
        .collect();
    format!("[{}]", inner.join(", "))
}

pub fn is_gnome_desktop() -> bool {
    let desktop = env::var("XDG_CURRENT_DESKTOP")
        .unwrap_or_default()
        .to_ascii_lowercase();
    desktop.contains("gnome") || desktop.contains("ubuntu")
}

pub fn list_gnome_hotkeys() -> Result<Vec<InstalledHotkey>> {
    let raw = run_gsettings(&["get", MEDIA_KEYS_SCHEMA, "custom-keybindings"])?;
    let paths = parse_gvariant_str_list(&raw);
    let mut out = Vec::new();
    for slot in [QUICK_SLOT, POINT_SLOT] {
        if paths.iter().any(|p| p == slot) {
            let schema = format!("{CUSTOM_KEY_SCHEMA}:{slot}");
            let name = run_gsettings(&["get", &schema, "name"])?
                .trim_matches('\'')
                .to_string();
            let command = run_gsettings(&["get", &schema, "command"])?
                .trim_matches('\'')
                .to_string();
            let binding = run_gsettings(&["get", &schema, "binding"])?
                .trim_matches('\'')
                .to_string();
            let human_binding = parse_hotkey(&binding)
                .map(|b| b.to_human())
                .unwrap_or_else(|_| binding.clone());
            out.push(InstalledHotkey {
                slot: slot.to_string(),
                name,
                command,
                binding,
                human_binding,
            });
        }
    }
    Ok(out)
}

/// Sync the hotkeys stored in `cfg` to the current desktop environment.
pub fn sync_hotkeys(cfg: &AppConfig, bin_path: &str) -> Result<HotkeySyncReport> {
    let quick = parse_hotkey(&cfg.hotkeys.quick_capture)?;
    let point = parse_hotkey(&cfg.hotkeys.point_capture)?;
    let desktop = env::var("XDG_CURRENT_DESKTOP").unwrap_or_else(|_| "unknown".into());

    let quick_cmd = format!("{bin_path} capture");
    let point_cmd = if cfg.hotkeys.point_quick_commit {
        format!("{bin_path} point --quick")
    } else {
        format!("{bin_path} point")
    };

    if is_gnome_desktop() && Command::new("gsettings").arg("--version").output().is_ok() {
        let raw = run_gsettings(&["get", MEDIA_KEYS_SCHEMA, "custom-keybindings"])?;
        let mut paths = parse_gvariant_str_list(&raw);

        let entries = [
            (
                QUICK_SLOT,
                "Spotbeam: Quick Capture",
                quick_cmd,
                quick.to_gnome(),
                quick.to_human(),
            ),
            (
                POINT_SLOT,
                "Spotbeam: Point & Highlight",
                point_cmd,
                point.to_gnome(),
                point.to_human(),
            ),
        ];

        let mut installed = Vec::new();
        for (slot, name, command, gnome_binding, human_binding) in entries {
            if !paths.iter().any(|p| p == slot) {
                paths.push(slot.to_string());
            }
            let schema = format!("{CUSTOM_KEY_SCHEMA}:{slot}");
            run_gsettings(&["set", &schema, "name", name])?;
            run_gsettings(&["set", &schema, "command", &command])?;
            run_gsettings(&["set", &schema, "binding", &gnome_binding])?;
            installed.push(InstalledHotkey {
                slot: slot.to_string(),
                name: name.to_string(),
                command,
                binding: gnome_binding,
                human_binding,
            });
        }

        let formatted = format_gvariant_str_list(&paths);
        run_gsettings(&["set", MEDIA_KEYS_SCHEMA, "custom-keybindings", &formatted])?;

        return Ok(HotkeySyncReport {
            desktop,
            applied_backend: "gnome-gsettings".to_string(),
            installed,
            manual_instructions: None,
        });
    }

    // Non-GNOME desktop: provide ready-to-paste Hyprland / Sway / generic instructions.
    let instructions = format!(
        "# Hyprland (~/.config/hypr/hyprland.conf):\n\
         bind = {}, exec, {}\n\
         bind = {}, exec, {}\n\n\
         # Sway (~/.config/sway/config):\n\
         bindsym {} exec {}\n\
         bindsym {} exec {}",
        quick.to_hyprland(),
        quick_cmd,
        point.to_hyprland(),
        point_cmd,
        quick.to_sway(),
        quick_cmd,
        point.to_sway(),
        point_cmd,
    );

    Ok(HotkeySyncReport {
        desktop,
        applied_backend: "manual".to_string(),
        installed: Vec::new(),
        manual_instructions: Some(instructions),
    })
}

/// Remove only Spotbeam's custom keybindings from GNOME (preserving all other shortcuts).
pub fn uninstall_gnome_hotkeys() -> Result<Vec<String>> {
    let raw = run_gsettings(&["get", MEDIA_KEYS_SCHEMA, "custom-keybindings"])?;
    let paths = parse_gvariant_str_list(&raw);
    let mut kept = Vec::new();
    let mut removed = Vec::new();
    for p in paths {
        if p == QUICK_SLOT
            || p == POINT_SLOT
            || p == format!("{BASE_PATH}/scrn-capture/")
            || p == format!("{BASE_PATH}/scrn-point/")
        {
            removed.push(p);
        } else {
            kept.push(p);
        }
    }
    if !removed.is_empty() {
        let formatted = format_gvariant_str_list(&kept);
        run_gsettings(&["set", MEDIA_KEYS_SCHEMA, "custom-keybindings", &formatted])?;
    }
    Ok(removed)
}
