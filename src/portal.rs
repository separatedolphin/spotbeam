//! Native pure-Rust D-Bus client for XDG Desktop Portal Screenshot (with wlroots/X11 fallbacks).

use std::collections::HashMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use thiserror::Error;
use url::Url;
use uuid::Uuid;
use zbus::blocking::{Connection, Proxy};
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};

#[derive(Debug, Error)]
pub enum CaptureError {
    #[error("Screenshot cancelled by user.")]
    Cancelled,
    #[error("{0}")]
    Failed(String),
}

fn copy_and_cleanup(
    src: &Path,
    dest: &Path,
    keep_portal_copy: bool,
) -> Result<PathBuf, CaptureError> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| CaptureError::Failed(format!("Failed to create dir: {e}")))?;
    }
    let same_file = fs::canonicalize(src).ok() == fs::canonicalize(dest).ok();
    if !same_file {
        fs::copy(src, dest)
            .map_err(|e| CaptureError::Failed(format!("Failed to copy screenshot: {e}")))?;
        if !keep_portal_copy {
            let _ = fs::remove_file(src);
        }
    }
    Ok(dest.to_path_buf())
}

fn capture_via_xdg_portal(
    dest_path: &Path,
    interactive: bool,
    keep_portal_copy: bool,
) -> Result<PathBuf, CaptureError> {
    let conn = Connection::session()
        .map_err(|e| CaptureError::Failed(format!("D-Bus session connection failed: {e}")))?;

    let unique_name = conn
        .unique_name()
        .ok_or_else(|| CaptureError::Failed("D-Bus connection has no unique name".into()))?
        .as_str()
        .to_string();
    let sender = unique_name.trim_start_matches(':').replace('.', "_");
    let token = format!(
        "spotbeam_{}_{}",
        std::process::id(),
        &Uuid::new_v4().simple().to_string()[..12]
    );
    let expected_path = format!("/org/freedesktop/portal/desktop/request/{sender}/{token}");

    // Subscribe to the Response signal on the predicted request object path BEFORE calling Screenshot.
    let req_proxy = Proxy::new(
        &conn,
        "org.freedesktop.portal.Desktop",
        expected_path.as_str(),
        "org.freedesktop.portal.Request",
    )
    .map_err(|e| CaptureError::Failed(format!("Failed to create Request proxy: {e}")))?;

    let mut response_iter = req_proxy.receive_signal("Response").map_err(|e| {
        CaptureError::Failed(format!("Failed to subscribe to Response signal: {e}"))
    })?;

    let portal_proxy = Proxy::new(
        &conn,
        "org.freedesktop.portal.Desktop",
        "/org/freedesktop/portal/desktop",
        "org.freedesktop.portal.Screenshot",
    )
    .map_err(|e| CaptureError::Failed(format!("Failed to create Screenshot portal proxy: {e}")))?;

    let mut options: HashMap<&str, Value<'_>> = HashMap::new();
    options.insert("handle_token", Value::from(token.as_str()));
    options.insert("interactive", Value::from(interactive));

    let returned_handle: OwnedObjectPath = portal_proxy
        .call("Screenshot", &("", options))
        .map_err(|e| CaptureError::Failed(format!("Portal Screenshot call failed: {e}")))?;

    // If an older portal returned a different request path, subscribe there instead.
    let msg = if returned_handle.as_str() != expected_path {
        let alt_proxy = Proxy::new(
            &conn,
            "org.freedesktop.portal.Desktop",
            returned_handle.as_str(),
            "org.freedesktop.portal.Request",
        )
        .map_err(|e| CaptureError::Failed(format!("Failed to create alt Request proxy: {e}")))?;
        let mut alt_iter = alt_proxy
            .receive_signal("Response")
            .map_err(|e| CaptureError::Failed(format!("Failed to subscribe alt Response: {e}")))?;
        alt_iter.next().ok_or_else(|| {
            CaptureError::Failed("Portal Response stream ended unexpectedly".into())
        })?
    } else {
        response_iter.next().ok_or_else(|| {
            CaptureError::Failed("Portal Response stream ended unexpectedly".into())
        })?
    };

    let (response_code, results): (u32, HashMap<String, OwnedValue>) = msg
        .body()
        .deserialize()
        .map_err(|e| CaptureError::Failed(format!("Malformed portal Response payload: {e}")))?;

    match response_code {
        0 => {}
        1 => return Err(CaptureError::Cancelled),
        other => {
            return Err(CaptureError::Failed(format!(
                "Screenshot portal returned error code {other}"
            )))
        }
    }

    let uri_val = results
        .get("uri")
        .ok_or_else(|| CaptureError::Failed("Portal succeeded but returned no 'uri'".into()))?;
    let uri_str: String = uri_val
        .try_clone()
        .and_then(String::try_from)
        .map_err(|e| CaptureError::Failed(format!("Portal 'uri' was not a string: {e}")))?;

    let parsed = Url::parse(&uri_str)
        .map_err(|e| CaptureError::Failed(format!("Invalid portal URI {uri_str:?}: {e}")))?;
    let src_path = parsed
        .to_file_path()
        .map_err(|_| CaptureError::Failed(format!("Portal URI is not a local file: {uri_str}")))?;

    if !src_path.is_file() {
        return Err(CaptureError::Failed(format!(
            "Portal screenshot file missing: {}",
            src_path.display()
        )));
    }

    copy_and_cleanup(&src_path, dest_path, keep_portal_copy)
}

fn which_exists(cmd: &str) -> bool {
    env::var_os("PATH")
        .map(|paths| {
            env::split_paths(&paths).any(|dir| {
                let candidate = dir.join(cmd);
                candidate.is_file()
            })
        })
        .unwrap_or(false)
}

fn capture_via_cli_fallback(dest_path: &Path, interactive: bool) -> Result<PathBuf, CaptureError> {
    if let Some(parent) = dest_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let session = env::var("XDG_SESSION_TYPE")
        .unwrap_or_default()
        .to_ascii_lowercase();

    if session == "wayland" && which_exists("grim") {
        let mut cmd = Command::new("grim");
        if interactive && which_exists("slurp") {
            let geom = Command::new("slurp")
                .output()
                .map_err(|e| CaptureError::Failed(format!("slurp failed: {e}")))?;
            let rect = String::from_utf8_lossy(&geom.stdout).trim().to_string();
            if !geom.status.success() || rect.is_empty() {
                return Err(CaptureError::Cancelled);
            }
            cmd.arg("-g").arg(rect);
        }
        let out = cmd
            .arg(dest_path)
            .output()
            .map_err(|e| CaptureError::Failed(format!("grim failed: {e}")))?;
        if !out.status.success() {
            return Err(CaptureError::Failed(format!(
                "grim exited with error: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            )));
        }
        return Ok(dest_path.to_path_buf());
    }

    if which_exists("maim") {
        let mut cmd = Command::new("maim");
        if interactive {
            cmd.arg("-s");
        }
        let out = cmd
            .arg(dest_path)
            .output()
            .map_err(|e| CaptureError::Failed(format!("maim failed: {e}")))?;
        if !out.status.success() {
            let stderr = String::from_utf8_lossy(&out.stderr);
            if stderr.to_ascii_lowercase().contains("cancel") {
                return Err(CaptureError::Cancelled);
            }
            return Err(CaptureError::Failed(format!(
                "maim failed: {}",
                stderr.trim()
            )));
        }
        return Ok(dest_path.to_path_buf());
    }

    if which_exists("scrot") {
        let mut cmd = Command::new("scrot");
        if interactive {
            cmd.arg("-s");
        }
        let out = cmd
            .arg(dest_path)
            .output()
            .map_err(|e| CaptureError::Failed(format!("scrot failed: {e}")))?;
        if !out.status.success() {
            return Err(CaptureError::Failed(format!(
                "scrot failed: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            )));
        }
        return Ok(dest_path.to_path_buf());
    }

    Err(CaptureError::Failed(
        "No supported screenshot backend available (tried XDG Desktop Portal, grim, maim, scrot)."
            .into(),
    ))
}

/// Capture a screenshot to `dest_path` via native XDG Desktop Portal D-Bus, falling back to CLI tools.
pub fn capture_screenshot(
    dest_path: &Path,
    interactive: bool,
    keep_portal_copy: bool,
) -> Result<PathBuf, CaptureError> {
    match capture_via_xdg_portal(dest_path, interactive, keep_portal_copy) {
        Ok(p) => Ok(p),
        Err(CaptureError::Cancelled) => Err(CaptureError::Cancelled),
        Err(portal_err) => match capture_via_cli_fallback(dest_path, interactive) {
            Ok(p) => Ok(p),
            Err(CaptureError::Cancelled) => Err(CaptureError::Cancelled),
            Err(fallback_err) => Err(CaptureError::Failed(format!(
                "XDG portal failed ({portal_err}); fallback failed ({fallback_err})"
            ))),
        },
    }
}

pub fn detect_environment() -> serde_json::Value {
    let portal_reachable = Connection::session().is_ok();
    serde_json::json!({
        "session_type": env::var("XDG_SESSION_TYPE").unwrap_or_else(|_| "unknown".into()),
        "desktop": env::var("XDG_CURRENT_DESKTOP").unwrap_or_else(|_| "unknown".into()),
        "wayland_display": env::var("WAYLAND_DISPLAY").unwrap_or_default(),
        "x11_display": env::var("DISPLAY").unwrap_or_default(),
        "dbus_session_available": portal_reachable,
        "native_overlay": "winit + softbuffer + tiny-skia",
        "fallbacks": {
            "grim": which_exists("grim"),
            "slurp": which_exists("slurp"),
            "maim": which_exists("maim"),
            "scrot": which_exists("scrot"),
            "gsettings": which_exists("gsettings"),
        }
    })
}
