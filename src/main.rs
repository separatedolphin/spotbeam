use std::env;
use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::Result;
use clap::{Parser, Subcommand};
use serde_json::json;

use spotbeam::config::{
    cache_dir, config_file_path, default_antigravity_plugin_dir, normalize_hotkey_str, AppConfig,
};
use spotbeam::hook::run_pre_invocation_hook;
use spotbeam::hotkeys::{
    is_kde_desktop, list_desktop_hotkeys, sync_hotkeys, uninstall_desktop_hotkeys,
};
use spotbeam::mcp::run_stdio_server;
use spotbeam::plugin::install_antigravity_plugin;
use spotbeam::portal::{detect_environment, CaptureError};
use spotbeam::store::{clear_captures, list_captures};
use spotbeam::workflows::{run_capture_workflow, run_point_workflow};

#[derive(Parser)]
#[command(
    name = "spotbeam",
    version,
    about = "Spotlight any spot on your screen and beam it straight into Antigravity."
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Quick capture (native Selection / Window / Screen) queued for Antigravity.
    Capture {
        /// Capture full screen non-interactively instead of opening the desktop selector.
        #[arg(long)]
        full: bool,
        /// Optional note attached to the capture metadata.
        #[arg(long, default_value = "")]
        note: String,
        /// Suppress desktop notification.
        #[arg(long)]
        no_notify: bool,
    },
    /// Capture screen/window then open the native Point & Highlight overlay.
    Point {
        /// Capture full screen non-interactively before opening the Point overlay.
        #[arg(long)]
        full: bool,
        /// Commit immediately on mouse release without waiting for Enter.
        #[arg(long)]
        quick: bool,
        /// Suppress desktop notification.
        #[arg(long)]
        no_notify: bool,
    },
    /// Run the MCP (Model Context Protocol) stdio server.
    Mcp,
    /// Run the Antigravity PreInvocation auto-attach lifecycle hook.
    Hook,
    /// Manage configurable desktop hotkeys.
    Hotkeys {
        #[command(subcommand)]
        action: HotkeyAction,
    },
    /// View or initialize ~/.config/spotbeam/config.toml.
    Config {
        #[command(subcommand)]
        action: ConfigAction,
    },
    /// List recent captures stored in the local cache.
    List {
        #[arg(long, default_value_t = 10)]
        limit: usize,
        /// Show only pending (unconsumed) hotkey captures.
        #[arg(long)]
        pending: bool,
    },
    /// Acknowledge pending captures, or delete cached files with --delete.
    Clear {
        /// Delete cached screenshot files from disk as well.
        #[arg(long)]
        delete: bool,
    },
    /// Show diagnostic status for environment, config, hotkeys, and capture queue.
    Status,
    /// Install or update the Spotbeam Antigravity plugin bundle (~/.gemini/config/plugins/spotbeam).
    InstallPlugin {
        /// Override target plugin directory.
        #[arg(long)]
        dir: Option<PathBuf>,
        /// Also sync configured desktop hotkeys after installing the plugin.
        #[arg(long)]
        sync_hotkeys: bool,
    },
}

#[derive(Subcommand)]
enum HotkeyAction {
    /// Display configured hotkeys and currently active desktop bindings.
    Show,
    /// Update one or both hotkeys in config.toml and immediately sync them to your desktop.
    Set {
        /// Quick Capture hotkey (e.g. "Ctrl+Alt+S", "Super+Shift+S", or "<Control><Alt>s").
        #[arg(long)]
        quick: Option<String>,
        /// Point & Highlight hotkey (e.g. "Ctrl+Alt+A", "Super+Shift+A", or "<Control><Alt>a").
        #[arg(long)]
        point: Option<String>,
        /// Enable or disable immediate commit on mouse release in Point overlay.
        #[arg(long)]
        point_quick_commit: Option<bool>,
    },
    /// Apply hotkeys from ~/.config/spotbeam/config.toml to your desktop environment.
    Sync,
    /// Remove Spotbeam's custom keybindings from GNOME.
    Uninstall,
}

#[derive(Subcommand)]
enum ConfigAction {
    /// Print the resolved configuration file path.
    Path,
    /// Print the current effective configuration as TOML.
    Show,
    /// Create ~/.config/spotbeam/config.toml with defaults (use --force to overwrite).
    Init {
        #[arg(long)]
        force: bool,
    },
}

fn current_binary_path() -> Result<PathBuf> {
    Ok(env::current_exe()?.canonicalize()?)
}

fn run(cli: Cli) -> Result<ExitCode> {
    match cli.command {
        Commands::Mcp => {
            run_stdio_server()?;
            Ok(ExitCode::SUCCESS)
        }
        Commands::Hook => {
            run_pre_invocation_hook()?;
            Ok(ExitCode::SUCCESS)
        }
        Commands::Capture {
            full,
            note,
            no_notify,
        } => {
            let cfg = AppConfig::load()?;
            match run_capture_workflow(&cfg, !full, "hotkey", true, &note, !no_notify) {
                Ok(rec) => {
                    println!("{}", serde_json::to_string_pretty(&rec)?);
                    Ok(ExitCode::SUCCESS)
                }
                Err(CaptureError::Cancelled) => Ok(ExitCode::SUCCESS),
                Err(CaptureError::Failed(msg)) => {
                    eprintln!("Error: {msg}");
                    Ok(ExitCode::FAILURE)
                }
            }
        }
        Commands::Point {
            full,
            quick,
            no_notify,
        } => {
            let cfg = AppConfig::load()?;
            let quick_commit = quick || cfg.hotkeys.point_quick_commit;
            match run_point_workflow(&cfg, !full, quick_commit, "hotkey", true, !no_notify) {
                Ok(rec) => {
                    println!("{}", serde_json::to_string_pretty(&rec)?);
                    Ok(ExitCode::SUCCESS)
                }
                Err(CaptureError::Cancelled) => Ok(ExitCode::SUCCESS),
                Err(CaptureError::Failed(msg)) => {
                    eprintln!("Error: {msg}");
                    Ok(ExitCode::FAILURE)
                }
            }
        }
        Commands::Hotkeys { action } => match action {
            HotkeyAction::Show => {
                let cfg = AppConfig::load()?;
                let active = list_desktop_hotkeys().ok();
                let backend = if is_kde_desktop() { "kde" } else { "gnome" };
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "config_path": config_file_path()?.display().to_string(),
                        "configured": cfg.hotkeys,
                        "desktop_backend": backend,
                        "active_desktop_bindings": active,
                    }))?
                );
                Ok(ExitCode::SUCCESS)
            }
            HotkeyAction::Set {
                quick,
                point,
                point_quick_commit,
            } => {
                let mut cfg = AppConfig::load()?;
                if let Some(q) = quick {
                    cfg.hotkeys.quick_capture = normalize_hotkey_str(&q)?;
                }
                if let Some(p) = point {
                    cfg.hotkeys.point_capture = normalize_hotkey_str(&p)?;
                }
                if let Some(qc) = point_quick_commit {
                    cfg.hotkeys.point_quick_commit = qc;
                }
                let saved = cfg.save()?;
                let bin = current_binary_path()?.to_string_lossy().to_string();
                let report = sync_hotkeys(&cfg, &bin)?;
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "saved_config": saved.display().to_string(),
                        "sync": report,
                    }))?
                );
                Ok(ExitCode::SUCCESS)
            }
            HotkeyAction::Sync => {
                let _ = AppConfig::ensure_exists()?;
                let cfg = AppConfig::load()?;
                let bin = current_binary_path()?.to_string_lossy().to_string();
                let report = sync_hotkeys(&cfg, &bin)?;
                println!("{}", serde_json::to_string_pretty(&report)?);
                Ok(ExitCode::SUCCESS)
            }
            HotkeyAction::Uninstall => {
                let removed = uninstall_desktop_hotkeys()?;
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({ "removed_slots": removed }))?
                );
                Ok(ExitCode::SUCCESS)
            }
        },
        Commands::Config { action } => match action {
            ConfigAction::Path => {
                println!("{}", config_file_path()?.display());
                Ok(ExitCode::SUCCESS)
            }
            ConfigAction::Show => {
                let cfg = AppConfig::load()?;
                print!("{}", cfg.to_commented_toml());
                Ok(ExitCode::SUCCESS)
            }
            ConfigAction::Init { force } => {
                let path = if force {
                    AppConfig::default().save()?
                } else {
                    AppConfig::ensure_exists()?
                };
                println!("Config ready at {}", path.display());
                Ok(ExitCode::SUCCESS)
            }
        },
        Commands::List { limit, pending } => {
            let recs = list_captures(limit, pending)?;
            println!("{}", serde_json::to_string_pretty(&recs)?);
            Ok(ExitCode::SUCCESS)
        }
        Commands::Clear { delete } => {
            let n = clear_captures(delete)?;
            let verb = if delete { "Deleted" } else { "Acknowledged" };
            println!("{verb} {n} capture(s).");
            Ok(ExitCode::SUCCESS)
        }
        Commands::Status => {
            let cfg = AppConfig::load()?;
            let active_hotkeys = list_desktop_hotkeys().ok();
            let pending = list_captures(30, true)?.len();
            let total = list_captures(30, false)?.len();
            let hotkeys_key = if is_kde_desktop() {
                "active_kde_hotkeys"
            } else {
                "active_gnome_hotkeys"
            };
            println!(
                "{}",
                serde_json::to_string_pretty(&json!({
                    "version": env!("CARGO_PKG_VERSION"),
                    "binary": current_binary_path()?.display().to_string(),
                    "config_path": config_file_path()?.display().to_string(),
                    "cache_dir": cache_dir()?.display().to_string(),
                    "config": cfg,
                    "pending_captures": pending,
                    "total_captures": total,
                    "environment": detect_environment(),
                    hotkeys_key: active_hotkeys,
                }))?
            );
            Ok(ExitCode::SUCCESS)
        }
        Commands::InstallPlugin {
            dir,
            sync_hotkeys: do_sync,
        } => {
            let _ = AppConfig::ensure_exists()?;
            let bin = current_binary_path()?;
            let target = match dir {
                Some(d) => d,
                None => default_antigravity_plugin_dir()?,
            };
            let installed_dir = install_antigravity_plugin(&target, &bin)?;
            let mut out = json!({
                "plugin_dir": installed_dir.display().to_string(),
                "binary": bin.display().to_string(),
                "config_path": config_file_path()?.display().to_string(),
            });
            if do_sync {
                let cfg = AppConfig::load()?;
                let report = sync_hotkeys(&cfg, &bin.to_string_lossy())?;
                out["hotkeys_sync"] = serde_json::to_value(report)?;
            }
            println!("{}", serde_json::to_string_pretty(&out)?);
            Ok(ExitCode::SUCCESS)
        }
    }
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(cli) {
        Ok(code) => code,
        Err(err) => {
            eprintln!("spotbeam error: {err:#}");
            ExitCode::FAILURE
        }
    }
}
