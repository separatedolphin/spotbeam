//! Configuration management (`~/.config/spotbeam/config.toml`), XDG paths, and hotkey parsing.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use directories::BaseDirs;
use serde::{Deserialize, Serialize};

pub const DEFAULT_QUICK_CAPTURE_HOTKEY: &str = "Ctrl+Alt+S";
pub const DEFAULT_POINT_CAPTURE_HOTKEY: &str = "Ctrl+Alt+A";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct HotkeyConfig {
    /// Shortcut for quick native desktop capture (Selection / Window / Screen).
    pub quick_capture: String,
    /// Shortcut for capture + native Point & Highlight overlay.
    pub point_capture: String,
    /// If true, releasing a click or drag in the Point overlay attaches immediately without Enter.
    pub point_quick_commit: bool,
}

impl Default for HotkeyConfig {
    fn default() -> Self {
        Self {
            quick_capture: DEFAULT_QUICK_CAPTURE_HOTKEY.to_string(),
            point_capture: DEFAULT_POINT_CAPTURE_HOTKEY.to_string(),
            point_quick_commit: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct CaptureConfig {
    /// How long (seconds) a hotkey capture stays eligible for automatic PreInvocation hook attachment.
    pub auto_attach_ttl_seconds: u64,
    /// Maximum number of captures retained on disk before pruning the oldest.
    pub max_captures: usize,
    /// Maximum width/height (pixels) when encoding images for MCP tool responses.
    pub max_dimension: u32,
    /// Zoomed crop width around a single clicked point (pixels).
    pub point_crop_width: u32,
    /// Zoomed crop height around a single clicked point (pixels).
    pub point_crop_height: u32,
    /// Keep the original screenshot file created by xdg-desktop-portal in addition to the cache copy.
    pub keep_portal_copy: bool,
    /// Send a native desktop notification after a hotkey capture succeeds.
    pub notify: bool,
}

impl Default for CaptureConfig {
    fn default() -> Self {
        Self {
            auto_attach_ttl_seconds: 900,
            max_captures: 30,
            max_dimension: 1920,
            point_crop_width: 640,
            point_crop_height: 440,
            keep_portal_copy: false,
            notify: true,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct AppConfig {
    pub hotkeys: HotkeyConfig,
    pub capture: CaptureConfig,
}

impl AppConfig {
    /// Load configuration from `~/.config/spotbeam/config.toml` (falling back to defaults if absent),
    /// applying any environment variable overrides.
    pub fn load() -> Result<Self> {
        let path = config_file_path()?;
        let mut cfg = if path.is_file() {
            let text = fs::read_to_string(&path)
                .with_context(|| format!("Failed to read config file {}", path.display()))?;
            toml::from_str::<AppConfig>(&text)
                .with_context(|| format!("Invalid TOML in {}", path.display()))?
        } else {
            AppConfig::default()
        };

        if let Ok(v) = env::var("SPOTBEAM_AUTO_ATTACH_TTL_SECONDS") {
            if let Ok(n) = v.parse::<u64>() {
                cfg.capture.auto_attach_ttl_seconds = n.max(30);
            }
        }
        if let Ok(v) = env::var("SPOTBEAM_MAX_CAPTURES") {
            if let Ok(n) = v.parse::<usize>() {
                cfg.capture.max_captures = n.max(5);
            }
        }
        if let Ok(v) = env::var("SPOTBEAM_MAX_DIMENSION") {
            if let Ok(n) = v.parse::<u32>() {
                cfg.capture.max_dimension = n.max(256);
            }
        }
        if let Ok(v) = env::var("SPOTBEAM_KEEP_PORTAL_COPY") {
            cfg.capture.keep_portal_copy =
                matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes");
        }

        // Validate hotkey syntax early so broken configs surface clear errors.
        let _ = parse_hotkey(&cfg.hotkeys.quick_capture)?;
        let _ = parse_hotkey(&cfg.hotkeys.point_capture)?;
        Ok(cfg)
    }

    /// Save configuration atomically with helpful comments.
    pub fn save(&self) -> Result<PathBuf> {
        let _ = parse_hotkey(&self.hotkeys.quick_capture)?;
        let _ = parse_hotkey(&self.hotkeys.point_capture)?;

        let path = config_file_path()?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let content = self.to_commented_toml();
        let tmp = path.with_extension("toml.tmp");
        fs::write(&tmp, content)?;
        fs::rename(&tmp, &path)?;
        Ok(path)
    }

    /// Ensure config file exists on disk without overwriting an existing user config.
    pub fn ensure_exists() -> Result<PathBuf> {
        let path = config_file_path()?;
        if !path.is_file() {
            AppConfig::default().save()?;
        }
        Ok(path)
    }

    pub fn to_commented_toml(&self) -> String {
        format!(
            "# Spotbeam configuration\n\
             # After editing hotkeys here, run `spotbeam hotkeys sync` to apply them to your desktop.\n\
             \n\
             [hotkeys]\n\
             # Accepts human syntax (\"Ctrl+Alt+S\", \"Super+Shift+P\") or GNOME syntax (\"<Control><Alt>s\").\n\
             quick_capture = {quick:?}\n\
             point_capture = {point:?}\n\
             # Set true to commit Point & Highlight immediately on mouse release without pressing Enter.\n\
             point_quick_commit = {quick_commit}\n\
             \n\
             [capture]\n\
             # Seconds a hotkey capture remains eligible for automatic Antigravity hook injection.\n\
             auto_attach_ttl_seconds = {ttl}\n\
             # Maximum screenshots retained on disk before oldest are pruned.\n\
             max_captures = {max_cap}\n\
             # Maximum width/height (px) for images returned over MCP.\n\
             max_dimension = {max_dim}\n\
             # Zoomed crop dimensions (px) around a single clicked point.\n\
             point_crop_width = {crop_w}\n\
             point_crop_height = {crop_h}\n\
             # Keep the temporary file written by xdg-desktop-portal.\n\
             keep_portal_copy = {keep_portal}\n\
             # Show a desktop notification after hotkey captures.\n\
             notify = {notify}\n",
            quick = self.hotkeys.quick_capture,
            point = self.hotkeys.point_capture,
            quick_commit = self.hotkeys.point_quick_commit,
            ttl = self.capture.auto_attach_ttl_seconds,
            max_cap = self.capture.max_captures,
            max_dim = self.capture.max_dimension,
            crop_w = self.capture.point_crop_width,
            crop_h = self.capture.point_crop_height,
            keep_portal = self.capture.keep_portal_copy,
            notify = self.capture.notify,
        )
    }
}

/// Canonical parsed desktop keyboard shortcut.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HotkeyBinding {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub super_key: bool,
    pub key: String,
}

impl HotkeyBinding {
    /// Format in human-readable form (e.g., `Ctrl+Alt+S`).
    pub fn to_human(&self) -> String {
        let mut parts = Vec::new();
        if self.ctrl {
            parts.push("Ctrl".to_string());
        }
        if self.alt {
            parts.push("Alt".to_string());
        }
        if self.shift {
            parts.push("Shift".to_string());
        }
        if self.super_key {
            parts.push("Super".to_string());
        }
        parts.push(display_key(&self.key));
        parts.join("+")
    }

    /// Format as a GNOME/GTK accelerator string (e.g., `<Control><Alt>s`).
    pub fn to_gnome(&self) -> String {
        let mut out = String::new();
        if self.ctrl {
            out.push_str("<Control>");
        }
        if self.alt {
            out.push_str("<Alt>");
        }
        if self.shift {
            out.push_str("<Shift>");
        }
        if self.super_key {
            out.push_str("<Super>");
        }
        out.push_str(&gnome_key(&self.key));
        out
    }

    /// Format as a Hyprland `bind` modifier + key pair (e.g., `CTRL ALT, S`).
    pub fn to_hyprland(&self) -> String {
        let mut mods = Vec::new();
        if self.ctrl {
            mods.push("CTRL");
        }
        if self.alt {
            mods.push("ALT");
        }
        if self.shift {
            mods.push("SHIFT");
        }
        if self.super_key {
            mods.push("SUPER");
        }
        format!("{}, {}", mods.join(" "), display_key(&self.key))
    }

    /// Format as a Sway `bindsym` accelerator (e.g., `Ctrl+Alt+s`).
    pub fn to_sway(&self) -> String {
        let mut parts = Vec::new();
        if self.ctrl {
            parts.push("Ctrl".to_string());
        }
        if self.alt {
            parts.push("Alt".to_string());
        }
        if self.shift {
            parts.push("Shift".to_string());
        }
        if self.super_key {
            parts.push("Mod4".to_string());
        }
        parts.push(gnome_key(&self.key));
        parts.join("+")
    }

    /// Format as a KDE Plasma `kglobalshortcutsrc` shortcut string (e.g., `Ctrl+Alt+S`, `Meta+Shift+Print`).
    pub fn to_kde(&self) -> String {
        let mut parts = Vec::new();
        if self.ctrl {
            parts.push("Ctrl".to_string());
        }
        if self.alt {
            parts.push("Alt".to_string());
        }
        if self.shift {
            parts.push("Shift".to_string());
        }
        if self.super_key {
            parts.push("Meta".to_string());
        }
        parts.push(kde_key(&self.key));
        parts.join("+")
    }
}

fn display_key(key: &str) -> String {
    if key.len() == 1 {
        key.to_ascii_uppercase()
    } else {
        key.to_string()
    }
}

fn gnome_key(key: &str) -> String {
    if key.len() == 1 {
        key.to_ascii_lowercase()
    } else {
        key.to_string()
    }
}

fn kde_key(key: &str) -> String {
    if key.len() == 1 {
        return key.to_ascii_uppercase();
    }
    match key {
        "Escape" => "Esc".to_string(),
        "BackSpace" => "Backspace".to_string(),
        "Delete" => "Del".to_string(),
        "Insert" => "Ins".to_string(),
        "Page_Up" => "PgUp".to_string(),
        "Page_Down" => "PgDown".to_string(),
        "space" => "Space".to_string(),
        "grave" => "`".to_string(),
        "minus" => "-".to_string(),
        "equal" => "=".to_string(),
        "slash" => "/".to_string(),
        "backslash" => "\\".to_string(),
        "semicolon" => ";".to_string(),
        "comma" => ",".to_string(),
        "period" => ".".to_string(),
        other => other.to_string(),
    }
}

fn canonicalize_key_name(raw: &str) -> Result<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        bail!("Hotkey is missing a non-modifier key.");
    }
    if trimmed.len() == 1 {
        let ch = trimmed.chars().next().unwrap();
        if ch.is_ascii_alphanumeric() {
            return Ok(ch.to_ascii_lowercase().to_string());
        }
    }
    let lower = trimmed.to_ascii_lowercase();
    let mapped = match lower.as_str() {
        "print" | "printscreen" | "prtsc" | "sysrq" => "Print".to_string(),
        "space" => "space".to_string(),
        "tab" => "Tab".to_string(),
        "return" | "enter" => "Return".to_string(),
        "escape" | "esc" => "Escape".to_string(),
        "backspace" => "BackSpace".to_string(),
        "delete" | "del" => "Delete".to_string(),
        "insert" | "ins" => "Insert".to_string(),
        "home" => "Home".to_string(),
        "end" => "End".to_string(),
        "pageup" | "pgup" | "prior" => "Page_Up".to_string(),
        "pagedown" | "pgdn" | "next" => "Page_Down".to_string(),
        "up" => "Up".to_string(),
        "down" => "Down".to_string(),
        "left" => "Left".to_string(),
        "right" => "Right".to_string(),
        "grave" | "backtick" | "`" => "grave".to_string(),
        "minus" | "-" => "minus".to_string(),
        "equal" | "equals" | "=" => "equal".to_string(),
        "slash" | "/" => "slash".to_string(),
        "backslash" | "\\" => "backslash".to_string(),
        "semicolon" | ";" => "semicolon".to_string(),
        "comma" | "," => "comma".to_string(),
        "period" | "." => "period".to_string(),
        _ if lower.starts_with('f')
            && lower[1..]
                .parse::<u8>()
                .ok()
                .is_some_and(|n| (1..=24).contains(&n)) =>
        {
            format!("F{}", &lower[1..])
        }
        _ => {
            if trimmed
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_')
            {
                trimmed.to_string()
            } else {
                bail!("Unsupported key token in hotkey: {trimmed:?}");
            }
        }
    };
    Ok(mapped)
}

/// Parse either human-readable shortcuts (`Ctrl+Alt+S`, `Super+Shift+P`) or GNOME
/// accelerator strings (`<Control><Alt>s`, `<Primary><Shift>Print`).
pub fn parse_hotkey(input: &str) -> Result<HotkeyBinding> {
    let s = input.trim();
    if s.is_empty() {
        bail!("Hotkey cannot be empty.");
    }

    let mut binding = HotkeyBinding {
        ctrl: false,
        alt: false,
        shift: false,
        super_key: false,
        key: String::new(),
    };

    if s.contains('<') {
        let mut rest = s;
        while let Some(start) = rest.find('<') {
            if start != 0 {
                bail!("Unexpected text before modifier in hotkey {input:?}");
            }
            let end = rest
                .find('>')
                .with_context(|| format!("Unclosed modifier '<' in hotkey {input:?}"))?;
            let modifier = &rest[1..end];
            apply_modifier(&mut binding, modifier)?;
            rest = &rest[end + 1..];
        }
        binding.key = canonicalize_key_name(rest)?;
    } else {
        let parts: Vec<&str> = s
            .split('+')
            .map(str::trim)
            .filter(|p| !p.is_empty())
            .collect();
        if parts.is_empty() {
            bail!("Hotkey {input:?} is empty.");
        }
        for token in &parts[..parts.len() - 1] {
            apply_modifier(&mut binding, token)?;
        }
        binding.key = canonicalize_key_name(parts[parts.len() - 1])?;
    }

    Ok(binding)
}

fn apply_modifier(binding: &mut HotkeyBinding, token: &str) -> Result<()> {
    match token.trim().to_ascii_lowercase().as_str() {
        "ctrl" | "control" | "primary" => binding.ctrl = true,
        "alt" | "mod1" => binding.alt = true,
        "shift" => binding.shift = true,
        "super" | "meta" | "win" | "cmd" | "mod4" => binding.super_key = true,
        other => bail!("Unknown modifier {other:?}. Supported modifiers: Ctrl, Alt, Shift, Super."),
    }
    Ok(())
}

pub fn config_dir() -> Result<PathBuf> {
    let dir = if let Ok(override_dir) = env::var("SPOTBEAM_CONFIG_DIR") {
        PathBuf::from(override_dir)
    } else if let Some(base) = BaseDirs::new() {
        base.config_dir().join("spotbeam")
    } else {
        PathBuf::from(".").join(".spotbeam-config")
    };
    fs::create_dir_all(&dir)?;
    Ok(dir)
}

pub fn config_file_path() -> Result<PathBuf> {
    Ok(config_dir()?.join("config.toml"))
}

pub fn cache_dir() -> Result<PathBuf> {
    let dir = if let Ok(override_dir) = env::var("SPOTBEAM_CACHE_DIR") {
        PathBuf::from(override_dir)
    } else if let Some(base) = BaseDirs::new() {
        base.cache_dir().join("spotbeam")
    } else {
        PathBuf::from(".").join(".spotbeam-cache")
    };
    fs::create_dir_all(&dir)?;
    Ok(dir)
}

pub fn captures_dir() -> Result<PathBuf> {
    let dir = cache_dir()?.join("captures");
    fs::create_dir_all(&dir)?;
    Ok(dir)
}

pub fn state_path() -> Result<PathBuf> {
    Ok(cache_dir()?.join("state.json"))
}

pub fn lock_path() -> Result<PathBuf> {
    Ok(cache_dir()?.join(".lock"))
}

pub fn default_antigravity_plugin_dir() -> Result<PathBuf> {
    let home = BaseDirs::new()
        .map(|b| b.home_dir().to_path_buf())
        .or_else(|| env::var_os("HOME").map(PathBuf::from))
        .context("Could not determine home directory")?;
    Ok(home
        .join(".gemini")
        .join("config")
        .join("plugins")
        .join("spotbeam"))
}

pub fn normalize_hotkey_str(input: &str) -> Result<String> {
    Ok(parse_hotkey(input)?.to_human())
}

pub fn ensure_parent(path: &Path) -> Result<()> {
    if let Some(p) = path.parent() {
        fs::create_dir_all(p)?;
    }
    Ok(())
}
