//! Built-in Antigravity plugin installer (`spotbeam install-plugin`).

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde_json::json;

const LOGO_SVG: &str = include_str!("../plugin/assets/logo.svg");

const AGENTS_MD: &str = r#"# Spotbeam Screen Context Rules

You have access to the **Spotbeam** MCP server (`spotbeam_mcp`) and a hotkey-triggered screen capture hook.

1. **Auto-attached hotkey captures**: Whenever a `[Spotbeam Screen Context]` system message announces one or more pending `capture_id`s from a user hotkey press, immediately call `get_capture(capture_id="...")` from the Spotbeam MCP server **before** answering so you can visually inspect the captured area and any annotated context view. If the MCP tool is temporarily unavailable, fall back to `read_file` on the reported `image_path` (and `context_image_path` if present).
2. **On-demand screen inspection**: When the user asks you to look at their screen (e.g., "look at my screen", "on my screen", "what's on my screen", "see this window"), call `capture_screen` (or `get_latest_capture` first if they say they just beamed a capture).
3. **Interactive pointing**: When the user wants to select or point to a specific part of their screen or active window right now, call `capture_region_interactive` (set `point_overlay: true` when they want to drop a reticle or callout box inside a window or screen with surrounding context).
4. **Two-image point captures**: When a capture returns both a focused/cropped image and an annotated full-context image, use Image 1 for fine text and UI details and Image 2 to understand where the pointed element sits within the window or desktop.
5. **Configurable hotkeys**: When the user asks to view or change their Spotbeam keyboard shortcuts, call `get_config` or `configure_hotkeys`.
"#;

const PLUGIN_README: &str = r#"# Spotbeam — Antigravity Plugin

Spotlight any spot on your screen and beam it straight into Antigravity.

- **Quick Capture Hotkey** (default `Ctrl+Alt+S`): Opens the native desktop selector (Selection / Window / Screen) and queues the capture for your next Antigravity prompt.
- **Point & Highlight Hotkey** (default `Ctrl+Alt+A`): Click a spot or drag a box inside any window or screen (with an optional note), automatically attaching both a zoomed crop and an annotated context image.
- **Configurable Hotkeys**: Edit `~/.config/spotbeam/config.toml`, run `spotbeam hotkeys set`, or ask Antigravity directly to change your Spotbeam shortcuts.
- **On-Demand MCP**: Say *"look at my screen"* or *"what's on my screen?"* anytime.
"#;

/// Install or refresh the Spotbeam Antigravity plugin bundle in `plugin_dir`.
pub fn install_antigravity_plugin(plugin_dir: &Path, binary_path: &Path) -> Result<PathBuf> {
    let assets_dir = plugin_dir.join("assets");
    let rules_dir = plugin_dir.join("rules");
    fs::create_dir_all(&assets_dir)?;
    fs::create_dir_all(&rules_dir)?;

    let bin_str = binary_path
        .to_str()
        .context("Spotbeam binary path is not valid UTF-8")?;

    let plugin_json = json!({
        "name": "spotbeam",
        "displayName": "Spotbeam",
        "version": env!("CARGO_PKG_VERSION"),
        "description": "Spotlight any spot on your screen and beam it straight into Antigravity — native Rust MCP server, configurable hotkey point-and-area picker, and automatic context hook.",
        "logo": "assets/logo.svg",
        "author": "separatedolphin",
        "homepage": "https://github.com/separatedolphin/spotbeam",
        "repository": "https://github.com/separatedolphin/spotbeam",
        "suggestedPrompts": [
            "Look at my screen and explain what is happening",
            "Let me point to an area on my screen to ask about it",
            "Show my Spotbeam hotkey configuration"
        ]
    });

    let mcp_config = json!({
        "mcpServers": {
            "mcp": {
                "command": bin_str,
                "args": ["mcp"]
            }
        }
    });

    let hooks_json = json!({
        "spotbeam-auto-attach": {
            "PreInvocation": [
                {
                    "type": "command",
                    "command": format!("{bin_str} hook"),
                    "timeout": 10
                }
            ]
        }
    });

    fs::write(
        plugin_dir.join("plugin.json"),
        serde_json::to_string_pretty(&plugin_json)? + "\n",
    )?;
    fs::write(
        plugin_dir.join("mcp_config.json"),
        serde_json::to_string_pretty(&mcp_config)? + "\n",
    )?;
    fs::write(
        plugin_dir.join("hooks.json"),
        serde_json::to_string_pretty(&hooks_json)? + "\n",
    )?;
    fs::write(assets_dir.join("logo.svg"), LOGO_SVG)?;
    fs::write(rules_dir.join("AGENTS.md"), AGENTS_MD)?;
    fs::write(plugin_dir.join("README.md"), PLUGIN_README)?;

    Ok(plugin_dir.to_path_buf())
}
