//! Built-in Antigravity plugin installer (`spotbeam install-plugin`).

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde_json::json;

const LOGO_SVG: &str = include_str!("../plugin/assets/logo.svg");

const AGENTS_MD: &str = r#"# Spotbeam Screen Context Rules

You have access to the **Spotbeam** MCP server (`spotbeam_mcp`), a live **Spotbeam** MCP App side panel (`open_spotbeam_panel`), and a hotkey-triggered screen capture hook.

1. **Auto-attached captures (hook or chat-box context chip)**: Whenever a `[Spotbeam Screen Context]` system message OR an attached MCP resource URI `spotbeam://captures/<capture_id>` announces one or more `capture_id`s, immediately call `get_capture(capture_id="...")` from the Spotbeam MCP server **before** answering so you can visually inspect the captured area, coordinates, note, and any annotated context view. If an attached MCP App text chip says `🎯 spotbeam` (or `🎯 spotbeam (N)`) without a `[Spotbeam Screen Context]` hook message in the same turn, call `get_latest_capture(count=N)` immediately before answering. Avoid calling `get_capture` twice for the same `capture_id` in the same turn. If the MCP tool is temporarily unavailable, fall back to `read_file` on the reported `image_path` (and `context_image_path` if present).
2. **Live chat-box context indicator**: When the user wants to see a live indicator/chip in the current chat box whenever they capture something, or asks to open/show the Spotbeam panel, call `open_spotbeam_panel`. Once open in the side panel (even if hidden behind another tab), it watches for new hotkey captures and automatically attaches a live context chip above the chat box composer.
3. **On-demand screen inspection**: When the user asks you to look at their screen (e.g., "look at my screen", "on my screen", "what's on my screen", "see this window"), call `capture_screen` (or `get_latest_capture` first if they say they just beamed a capture).
4. **Interactive pointing**: When the user wants to select or point to a specific part of their screen or active window right now, call `capture_region_interactive` (set `point_overlay: true` when they want to drop a reticle or callout box inside a window or screen with surrounding context).
5. **Two-image point captures**: When a capture returns both a focused/cropped image and an annotated full-context image, use Image 1 for fine text and UI details and Image 2 to understand where the pointed element sits within the window or desktop.
6. **Configurable hotkeys**: When the user asks to view or change their Spotbeam keyboard shortcuts, call `get_config` or `configure_hotkeys`.
"#;

const SKILL_CAPTURE_MD: &str = r#"---
name: capture
description: >-
  Quickly capture a region, window, or full screen via Spotbeam right from the
  Antigravity chat box and inspect it immediately. Triggered by the /capture
  slash command.
---

# Spotbeam Quick Capture (`/capture`)

When this skill is invoked:

1. Check if the user passed `full` or asked for the entire screen (e.g., `/capture full`).
   - If so, call `capture_screen(interactive=false)` on `spotbeam_mcp`.
   - Otherwise, call `capture_screen(interactive=true)` on `spotbeam_mcp` so the native Selection / Window / Screen picker opens immediately.
2. If the user cancels the capture, acknowledge briefly and stop.
3. Once the image is returned, visually inspect it:
   - If the user included a question or instruction after `/capture`, answer or act on it directly using the captured screenshot.
   - If the user sent bare `/capture` with no question, briefly summarize what you see and ask what they'd like help with.
"#;

const SKILL_POINT_MD: &str = r#"---
name: point
description: >-
  Open Spotbeam's native Point & Highlight overlay right from the Antigravity
  chat box so the user can click a spot or drag a box (with an optional note)
  and send both a zoomed crop and annotated context view. Triggered by the
  /point slash command.
---

# Spotbeam Point & Highlight (`/point`)

When this skill is invoked:

1. Immediately call `capture_region_interactive(point_overlay=true)` on `spotbeam_mcp`.
2. If the user cancels the overlay, acknowledge briefly and stop.
3. Once the capture is returned, use **Image 1** (zoomed crop) for fine text and UI details and **Image 2** (annotated full context) to understand where the pointed element sits within the window or screen.
4. Answer any question included after `/point` and/or in the capture's `user_note`. If no question was provided, briefly describe what the user pointed to and ask how they'd like to proceed.
"#;

const PLUGIN_README: &str = r#"# Spotbeam — Antigravity Plugin

Spotlight any spot on your screen and beam it straight into Antigravity.

- **Chat Slash Commands**: Type `/capture` (or `/capture full`) for an immediate screen/window/region capture, or `/point` to launch the native Point & Highlight overlay straight from the chat box.
- **Live Chat-Box Context Indicator**: Open the **Spotbeam** side panel (`Overview → Plugins → Spotbeam` or `+ → Spotbeam`) to watch for hotkey captures and automatically display a live `🎯 spotbeam` context chip above your current chat box whenever new Spotbeam context is ready.
- **Quick Capture Hotkey** (default `Ctrl+Alt+S`): Opens the native desktop selector (Selection / Window / Screen) and queues the capture for your next Antigravity prompt.
- **Point & Highlight Hotkey** (default `Ctrl+Alt+A`): Click a spot or drag a box inside any window or screen (with an optional note), automatically attaching both a zoomed crop and an annotated context image.
- **Configurable Hotkeys**: Edit `~/.config/spotbeam/config.toml`, run `spotbeam hotkeys set`, or ask Antigravity directly to change your Spotbeam shortcuts.
- **On-Demand MCP**: Say *"look at my screen"* or *"what's on my screen?"* anytime.
"#;

/// Install or refresh the Spotbeam Antigravity plugin bundle in `plugin_dir`.
pub fn install_antigravity_plugin(plugin_dir: &Path, binary_path: &Path) -> Result<PathBuf> {
    let assets_dir = plugin_dir.join("assets");
    let rules_dir = plugin_dir.join("rules");
    let capture_skill_dir = plugin_dir.join("skills").join("capture");
    let point_skill_dir = plugin_dir.join("skills").join("point");
    fs::create_dir_all(&assets_dir)?;
    fs::create_dir_all(&rules_dir)?;
    fs::create_dir_all(&capture_skill_dir)?;
    fs::create_dir_all(&point_skill_dir)?;

    let bin_str = binary_path
        .to_str()
        .context("Spotbeam binary path is not valid UTF-8")?;

    let plugin_json = json!({
        "$schema": "https://antigravity.google/schemas/v1/plugin.json",
        "name": "spotbeam",
        "displayName": "Spotbeam",
        "version": env!("CARGO_PKG_VERSION"),
        "description": "Spotlight any spot on your screen and beam it into Antigravity — native Rust MCP App side panel, chat-box context chip, /capture & /point commands, and hotkeys.",
        "logo": "assets/logo.svg",
        "author": {
            "name": "separatedolphin",
            "url": "https://github.com/separatedolphin"
        },
        "homepage": "https://github.com/separatedolphin/spotbeam",
        "repository": "https://github.com/separatedolphin/spotbeam",
        "license": "MIT",
        "keywords": [
            "screenshot",
            "screen-capture",
            "wayland",
            "mcp-app",
            "hotkeys",
            "visual-context"
        ],
        "suggestedPrompts": [
            "Open the Spotbeam live context panel",
            "Look at my screen and explain what is happening",
            "Let me point to an area on my screen to ask about it"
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
    fs::write(capture_skill_dir.join("SKILL.md"), SKILL_CAPTURE_MD)?;
    fs::write(point_skill_dir.join("SKILL.md"), SKILL_POINT_MD)?;
    fs::write(plugin_dir.join("README.md"), PLUGIN_README)?;

    Ok(plugin_dir.to_path_buf())
}
