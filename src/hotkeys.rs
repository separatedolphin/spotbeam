//! Configurable desktop hotkey synchronization (GNOME gsettings, KDE Plasma kwriteconfig6/kglobalaccel, + Hyprland/Sway snippets).

use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

use anyhow::{bail, Context, Result};
use directories::BaseDirs;
use serde::Serialize;

use crate::config::{parse_hotkey, AppConfig};

const MEDIA_KEYS_SCHEMA: &str = "org.gnome.settings-daemon.plugins.media-keys";
const CUSTOM_KEY_SCHEMA: &str = "org.gnome.settings-daemon.plugins.media-keys.custom-keybinding";
const BASE_PATH: &str = "/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings";

pub const QUICK_SLOT: &str =
    "/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/spotbeam-capture/";
pub const POINT_SLOT: &str =
    "/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/spotbeam-point/";

pub const KDE_QUICK_DESKTOP_ID: &str = "spotbeam-capture.desktop";
pub const KDE_POINT_DESKTOP_ID: &str = "spotbeam-point.desktop";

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

pub fn is_kde_desktop() -> bool {
    let desktop = env::var("XDG_CURRENT_DESKTOP")
        .unwrap_or_default()
        .to_ascii_lowercase();
    let session = env::var("DESKTOP_SESSION")
        .unwrap_or_default()
        .to_ascii_lowercase();
    desktop.contains("kde")
        || desktop.contains("plasma")
        || session.contains("plasma")
        || session.contains("kde")
}

fn find_kde_tool(candidates: &[&str]) -> Option<&'static str> {
    for &tool in candidates {
        if Command::new(tool).arg("--version").output().is_ok() {
            return Some(match tool {
                "kwriteconfig6" => "kwriteconfig6",
                "kwriteconfig5" => "kwriteconfig5",
                "kreadconfig6" => "kreadconfig6",
                "kreadconfig5" => "kreadconfig5",
                "qdbus6" => "qdbus6",
                "qdbus" => "qdbus",
                _ => continue,
            });
        }
    }
    None
}

fn run_kde_cmd(tool: &str, args: &[&str]) -> Result<String> {
    let out = Command::new(tool)
        .args(args)
        .output()
        .with_context(|| format!("Failed to execute `{tool} {}`", args.join(" ")))?;
    if !out.status.success() {
        bail!(
            "{tool} {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

pub fn kde_applications_dir() -> Result<PathBuf> {
    if let Ok(xdg_data) = env::var("XDG_DATA_HOME") {
        let trimmed = xdg_data.trim();
        if !trimmed.is_empty() {
            return Ok(PathBuf::from(trimmed).join("applications"));
        }
    }
    let data_dir = BaseDirs::new()
        .map(|b| b.data_local_dir().to_path_buf())
        .or_else(|| env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
        .context("Could not determine XDG data directory for KDE desktop entries")?;
    Ok(data_dir.join("applications"))
}

pub fn kde_desktop_entry_contents(name: &str, command: &str) -> String {
    format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name={name}\n\
         Exec={command}\n\
         NoDisplay=true\n\
         X-KDE-GlobalAccel-CommandShortcut=true\n"
    )
}

/// Parse the shortcut portion of a `kglobalshortcutsrc` value (e.g. `Ctrl+Alt+S,none,Spotbeam: Quick Capture`).
pub fn parse_kde_shortcut_entry(raw: &str) -> String {
    raw.split(',')
        .next()
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("none"))
        .unwrap_or("")
        .to_string()
}

fn parse_desktop_entry_field(contents: &str, key: &str) -> Option<String> {
    let prefix = format!("{key}=");
    contents
        .lines()
        .find_map(|line| line.strip_prefix(&prefix).map(|v| v.trim().to_string()))
}

fn reload_kglobalaccel() {
    if let Some(qdbus) = find_kde_tool(&["qdbus6", "qdbus"]) {
        let _ = Command::new(qdbus)
            .args([
                "org.kde.kglobalaccel",
                "/kglobalaccel",
                "org.kde.KGlobalAccel.reloadConfig",
            ])
            .output();
        let _ = Command::new(qdbus)
            .args([
                "org.kde.kglobalaccel",
                "/kglobalaccel",
                "blockGlobalShortcuts",
                "false",
            ])
            .output();
    }
}

pub fn list_kde_hotkeys() -> Result<Vec<InstalledHotkey>> {
    let apps_dir = kde_applications_dir()?;
    let read_tool = find_kde_tool(&["kreadconfig6", "kreadconfig5"]);
    let mut out = Vec::new();

    for (desktop_id, default_name) in [
        (KDE_QUICK_DESKTOP_ID, "Spotbeam: Quick Capture"),
        (KDE_POINT_DESKTOP_ID, "Spotbeam: Point & Highlight"),
    ] {
        let entry_path = apps_dir.join(desktop_id);
        let entry_contents = fs::read_to_string(&entry_path).ok();
        let raw_binding = if let Some(reader) = read_tool {
            run_kde_cmd(
                reader,
                &[
                    "--file",
                    "kglobalshortcutsrc",
                    "--group",
                    "services",
                    "--group",
                    desktop_id,
                    "--key",
                    "_launch",
                ],
            )
            .unwrap_or_default()
        } else {
            String::new()
        };
        let binding = parse_kde_shortcut_entry(&raw_binding);

        if entry_contents.is_none() && binding.is_empty() {
            continue;
        }

        let name = entry_contents
            .as_deref()
            .and_then(|c| parse_desktop_entry_field(c, "Name"))
            .unwrap_or_else(|| default_name.to_string());
        let command = entry_contents
            .as_deref()
            .and_then(|c| parse_desktop_entry_field(c, "Exec"))
            .unwrap_or_default();
        let human_binding = if binding.is_empty() {
            String::new()
        } else {
            parse_hotkey(&binding)
                .map(|b| b.to_human())
                .unwrap_or_else(|_| binding.clone())
        };

        out.push(InstalledHotkey {
            slot: format!("services/{desktop_id}"),
            name,
            command,
            binding,
            human_binding,
        });
    }

    Ok(out)
}

fn sync_kde_hotkeys(
    cfg: &AppConfig,
    bin_path: &str,
    desktop: String,
    write_tool: &str,
) -> Result<HotkeySyncReport> {
    let quick = parse_hotkey(&cfg.hotkeys.quick_capture)?;
    let point = parse_hotkey(&cfg.hotkeys.point_capture)?;

    let quick_cmd = format!("{bin_path} capture");
    let point_cmd = if cfg.hotkeys.point_quick_commit {
        format!("{bin_path} point --quick")
    } else {
        format!("{bin_path} point")
    };

    let apps_dir = kde_applications_dir()?;
    fs::create_dir_all(&apps_dir)
        .with_context(|| format!("Failed to create {}", apps_dir.display()))?;

    let entries = [
        (
            KDE_QUICK_DESKTOP_ID,
            "Spotbeam: Quick Capture",
            quick_cmd,
            quick.to_kde(),
            quick.to_human(),
        ),
        (
            KDE_POINT_DESKTOP_ID,
            "Spotbeam: Point & Highlight",
            point_cmd,
            point.to_kde(),
            point.to_human(),
        ),
    ];

    let mut installed = Vec::new();
    for (desktop_id, name, command, kde_binding, human_binding) in entries {
        let entry_path = apps_dir.join(desktop_id);
        fs::write(&entry_path, kde_desktop_entry_contents(name, &command))
            .with_context(|| format!("Failed to write {}", entry_path.display()))?;

        let shortcut_value = format!("{kde_binding},none,{name}");
        run_kde_cmd(
            write_tool,
            &[
                "--file",
                "kglobalshortcutsrc",
                "--group",
                "services",
                "--group",
                desktop_id,
                "--key",
                "_launch",
                &shortcut_value,
            ],
        )?;

        installed.push(InstalledHotkey {
            slot: format!("services/{desktop_id}"),
            name: name.to_string(),
            command,
            binding: kde_binding,
            human_binding,
        });
    }

    reload_kglobalaccel();

    let applied_backend = if write_tool == "kwriteconfig6" {
        "kde-kwriteconfig6"
    } else {
        "kde-kwriteconfig5"
    };

    Ok(HotkeySyncReport {
        desktop,
        applied_backend: applied_backend.to_string(),
        installed,
        manual_instructions: None,
    })
}

/// Remove Spotbeam's custom command shortcuts from KDE Plasma.
pub fn uninstall_kde_hotkeys() -> Result<Vec<String>> {
    let mut removed = Vec::new();
    let apps_dir = kde_applications_dir()?;
    let write_tool = find_kde_tool(&["kwriteconfig6", "kwriteconfig5"]);

    for desktop_id in [KDE_QUICK_DESKTOP_ID, KDE_POINT_DESKTOP_ID] {
        let mut touched = false;
        let entry_path = apps_dir.join(desktop_id);
        if entry_path.is_file() {
            fs::remove_file(&entry_path)
                .with_context(|| format!("Failed to remove {}", entry_path.display()))?;
            touched = true;
        }
        if let Some(writer) = write_tool {
            let _ = run_kde_cmd(
                writer,
                &[
                    "--file",
                    "kglobalshortcutsrc",
                    "--group",
                    "services",
                    "--group",
                    desktop_id,
                    "--key",
                    "_launch",
                    "--delete",
                ],
            );
            touched = true;
        }
        if touched {
            removed.push(format!("services/{desktop_id}"));
        }
    }

    if !removed.is_empty() {
        reload_kglobalaccel();
    }
    Ok(removed)
}

/// List Spotbeam hotkeys registered in the active desktop environment (GNOME or KDE Plasma).
pub fn list_desktop_hotkeys() -> Result<Vec<InstalledHotkey>> {
    if is_kde_desktop() {
        list_kde_hotkeys()
    } else {
        list_gnome_hotkeys()
    }
}

/// Remove Spotbeam hotkeys from the active desktop environment (GNOME or KDE Plasma).
pub fn uninstall_desktop_hotkeys() -> Result<Vec<String>> {
    if is_kde_desktop() {
        uninstall_kde_hotkeys()
    } else {
        uninstall_gnome_hotkeys()
    }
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

    if is_kde_desktop() {
        if let Some(write_tool) = find_kde_tool(&["kwriteconfig6", "kwriteconfig5"]) {
            return sync_kde_hotkeys(cfg, bin_path, desktop, write_tool);
        }
    }

    // Non-GNOME / non-KDE (or missing desktop tool): provide ready-to-paste instructions.
    let instructions = format!(
        "# Hyprland (~/.config/hypr/hyprland.conf):\n\
         bind = {}, exec, {}\n\
         bind = {}, exec, {}\n\n\
         # Sway (~/.config/sway/config):\n\
         bindsym {} exec {}\n\
         bindsym {} exec {}\n\n\
         # KDE Plasma (System Settings → Keyboard → Shortcuts):\n\
         # Quick Capture: {} -> {}\n\
         # Point & Highlight: {} -> {}",
        quick.to_hyprland(),
        quick_cmd,
        point.to_hyprland(),
        point_cmd,
        quick.to_sway(),
        quick_cmd,
        point.to_sway(),
        point_cmd,
        quick.to_kde(),
        quick_cmd,
        point.to_kde(),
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
