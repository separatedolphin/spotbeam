//! Native pure-Rust desktop notifications via D-Bus (`org.freedesktop.Notifications`).

use std::collections::HashMap;
use std::path::Path;

use zbus::blocking::{Connection, Proxy};
use zbus::zvariant::Value;

/// Best-effort native D-Bus desktop notification (never fails the capture workflow).
pub fn send_notification(title: &str, body: &str, image_path: Option<&Path>, timeout_ms: i32) {
    let _ = try_send_notification(title, body, image_path, timeout_ms);
}

fn try_send_notification(
    title: &str,
    body: &str,
    image_path: Option<&Path>,
    timeout_ms: i32,
) -> zbus::Result<()> {
    let conn = Connection::session()?;
    let proxy = Proxy::new(
        &conn,
        "org.freedesktop.Notifications",
        "/org/freedesktop/Notifications",
        "org.freedesktop.Notifications",
    )?;

    let mut hints: HashMap<&str, Value<'_>> = HashMap::new();
    hints.insert(
        "x-canonical-private-synchronous",
        Value::from("spotbeam-capture"),
    );

    let icon_str = image_path
        .filter(|p| p.is_file())
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_default();
    if !icon_str.is_empty() {
        hints.insert("image-path", Value::from(icon_str.as_str()));
    }

    let actions: Vec<&str> = Vec::new();
    let _id: u32 = proxy.call(
        "Notify",
        &(
            "Spotbeam",
            0u32,
            icon_str.as_str(),
            title,
            body,
            actions,
            hints,
            timeout_ms,
        ),
    )?;
    Ok(())
}
