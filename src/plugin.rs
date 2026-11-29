//! Built-in Antigravity plugin installer (`spotbeam install-plugin`).
//!
//! Shares a single source of truth with the portable Marketplace bundle under `plugin/`.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde_json::json;

const LOGO_SVG: &str = include_str!("../plugin/assets/logo.svg");
const AGENTS_MD: &str = include_str!("../plugin/rules/AGENTS.md");
const SKILL_CAPTURE_MD: &str = include_str!("../plugin/skills/capture/SKILL.md");
const SKILL_POINT_MD: &str = include_str!("../plugin/skills/point/SKILL.md");
const PLUGIN_README: &str = include_str!("../plugin/README.md");
const PLUGIN_JSON_TEMPLATE: &str = include_str!("../plugin/plugin.json");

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

    let mut plugin_json: serde_json::Value = serde_json::from_str(PLUGIN_JSON_TEMPLATE)
        .context("Embedded plugin/plugin.json is invalid JSON")?;
    plugin_json["version"] = json!(env!("CARGO_PKG_VERSION"));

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
