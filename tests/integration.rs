use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use image::{ImageFormat, Rgb, RgbImage};
use serde_json::{json, Value};
use tempfile::TempDir;

use spotbeam::config::{parse_hotkey, AppConfig};
use spotbeam::hotkeys::{format_gvariant_str_list, parse_gvariant_str_list};
use spotbeam::imaging::{
    compute_fit_transform, encode_image_for_mcp, prepare_box_capture, prepare_point_capture,
    widget_to_image_coords,
};
use spotbeam::store::{
    add_capture, allocate_capture_paths, claim_pending_for_conversation, clear_captures,
    generate_capture_id, local_iso_now, unix_now_f64, CaptureRecord, PointCoords,
};

fn spotbeam_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_spotbeam"))
}

fn create_sample_png(path: &Path, w: u32, h: u32) {
    let img = RgbImage::from_pixel(w, h, Rgb([28, 42, 68]));
    img.save_with_format(path, ImageFormat::Png).unwrap();
}

#[test]
fn hotkey_parser_supports_human_and_gnome_formats() {
    let h1 = parse_hotkey("Ctrl+Alt+S").unwrap();
    assert_eq!(h1.to_human(), "Ctrl+Alt+S");
    assert_eq!(h1.to_gnome(), "<Control><Alt>s");
    assert_eq!(h1.to_hyprland(), "CTRL ALT, S");
    assert_eq!(h1.to_sway(), "Ctrl+Alt+s");

    let h2 = parse_hotkey("<Super><Shift>Print").unwrap();
    assert_eq!(h2.to_human(), "Shift+Super+Print");
    assert_eq!(h2.to_gnome(), "<Shift><Super>Print");

    let h3 = parse_hotkey("Primary+Alt+F12").unwrap();
    assert_eq!(h3.to_human(), "Ctrl+Alt+F12");
    assert_eq!(h3.to_gnome(), "<Control><Alt>F12");

    assert!(parse_hotkey("").is_err());
    assert!(parse_hotkey("UnknownMod+S").is_err());
}

#[test]
fn gvariant_list_roundtrip() {
    let items = parse_gvariant_str_list(
        "['/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/custom0/', '/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/spotbeam-capture/']",
    );
    assert_eq!(items.len(), 2);
    assert!(parse_gvariant_str_list("@as []").is_empty());
    let formatted = format_gvariant_str_list(&items);
    assert_eq!(parse_gvariant_str_list(&formatted), items);
}

#[test]
fn imaging_transform_point_box_and_mcp_encoding() {
    let (scale, ox, oy) = compute_fit_transform(1000, 500, 600, 600, 50);
    assert!((scale - 0.5).abs() < 1e-4);
    assert!((ox - 50.0).abs() < 1e-4);
    assert!((oy - 175.0).abs() < 1e-4);
    assert_eq!(
        widget_to_image_coords(300.0, 300.0, 1000, 500, scale, ox, oy),
        (500, 250)
    );

    let td = TempDir::new().unwrap();
    let raw = td.path().join("raw.png");
    create_sample_png(&raw, 1200, 800);

    let pt_primary = td.path().join("pt_primary.png");
    let pt_ctx = td.path().join("pt_ctx.png");
    let pm = prepare_point_capture(&raw, 220, 180, &pt_primary, &pt_ctx, 400, 300).unwrap();
    assert_eq!((pm.crop_width, pm.crop_height), (400, 300));
    assert_eq!(image::image_dimensions(&pt_primary).unwrap(), (400, 300));
    assert_eq!(image::image_dimensions(&pt_ctx).unwrap(), (1200, 800));

    let box_primary = td.path().join("box_primary.png");
    let box_ctx = td.path().join("box_ctx.png");
    let bm = prepare_box_capture(&raw, 500, 400, 100, 120, &box_primary, &box_ctx).unwrap();
    assert_eq!(
        (bm.box_x, bm.box_y, bm.box_width, bm.box_height),
        (100, 120, 400, 280)
    );
    assert_eq!(image::image_dimensions(&box_primary).unwrap(), (400, 280));
    assert_eq!(image::image_dimensions(&box_ctx).unwrap(), (1200, 800));

    let big = td.path().join("big.png");
    create_sample_png(&big, 2400, 1200);
    let enc = encode_image_for_mcp(&big, 800).unwrap();
    assert_eq!(enc.mime_type, "image/png");
    assert_eq!((enc.width, enc.height), (800, 400));
    let bytes = BASE64.decode(&enc.base64_data).unwrap();
    let decoded = image::load_from_memory(&bytes).unwrap();
    assert_eq!((decoded.width(), decoded.height()), (800, 400));
}

#[test]
fn end_to_end_hook_mcp_and_config_subprocesses() {
    let cache_td = TempDir::new().unwrap();
    let config_td = TempDir::new().unwrap();

    // Seed a capture directly inside isolated cache dir
    std::env::set_var("SPOTBEAM_CACHE_DIR", cache_td.path());
    std::env::set_var("SPOTBEAM_CONFIG_DIR", config_td.path());

    let cfg = AppConfig::default();
    cfg.save().unwrap();

    // Verify hook returns {} when empty
    let hook_empty = Command::new(spotbeam_bin())
        .arg("hook")
        .env("SPOTBEAM_CACHE_DIR", cache_td.path())
        .env("SPOTBEAM_CONFIG_DIR", config_td.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    hook_empty
        .stdin
        .as_ref()
        .unwrap()
        .write_all(br#"{"conversationId":"conv-1","invocationNum":1}"#)
        .unwrap();
    let out0 = hook_empty.wait_with_output().unwrap();
    assert!(out0.status.success());
    let v0: Value = serde_json::from_slice(&out0.stdout).unwrap();
    assert_eq!(v0, json!({}));

    // Add a fresh point capture with context image
    let cap_id = generate_capture_id();
    let (primary, ctx) = allocate_capture_paths(&cap_id).unwrap();
    create_sample_png(&primary, 400, 300);
    create_sample_png(&ctx, 1280, 720);

    let rec = CaptureRecord {
        id: cap_id.clone(),
        created_at: unix_now_f64(),
        created_iso: local_iso_now(),
        mode: "point".into(),
        source: "hotkey".into(),
        image_path: primary.to_string_lossy().to_string(),
        width: 400,
        height: 300,
        context_image_path: Some(ctx.to_string_lossy().to_string()),
        context_width: Some(1280),
        context_height: Some(720),
        point: Some(PointCoords { x: 200, y: 150 }),
        selected_box: None,
        note: "why is this badge red?".into(),
        auto_attach: true,
        auto_attach_consumed: false,
        consumed_by_conversation: None,
        viewed_count: 0,
    };
    add_capture(rec, 30).unwrap();

    // First hook invocation claims and injects systemMessage + user_markdown
    let hook1 = Command::new(spotbeam_bin())
        .arg("hook")
        .env("SPOTBEAM_CACHE_DIR", cache_td.path())
        .env("SPOTBEAM_CONFIG_DIR", config_td.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    hook1
        .stdin
        .as_ref()
        .unwrap()
        .write_all(br#"{"conversationId":"conv-1","invocationNum":1}"#)
        .unwrap();
    let out1 = hook1.wait_with_output().unwrap();
    assert!(out1.status.success());
    let v1: Value = serde_json::from_slice(&out1.stdout).unwrap();
    let sys_text = v1["injectSteps"][0]["systemMessage"]["systemMessage"]
        .as_str()
        .unwrap();
    assert!(sys_text.contains(&cap_id));
    assert!(sys_text.contains("why is this badge red?"));
    let user_md = v1["injectSteps"][0]["systemMessage"]["metadata"]["user_markdown"]
        .as_str()
        .unwrap();
    assert!(user_md.contains("Spotbeam context attached"));

    // Second hook invocation must be idempotent ({})
    let claimed_again = claim_pending_for_conversation("conv-1", None, 900).unwrap();
    assert!(claimed_again.is_empty());

    // Spawn real MCP stdio server and exercise protocol end-to-end
    let mut mcp = Command::new(spotbeam_bin())
        .arg("mcp")
        .env("SPOTBEAM_CACHE_DIR", cache_td.path())
        .env("SPOTBEAM_CONFIG_DIR", config_td.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();

    let mut stdin = mcp.stdin.take().unwrap();
    let mut reader = BufReader::new(mcp.stdout.take().unwrap());

    let mut rpc = |msg: Value| -> Option<Value> {
        let line = serde_json::to_string(&msg).unwrap();
        writeln!(stdin, "{line}").unwrap();
        stdin.flush().unwrap();
        msg.get("id")?;
        let mut resp = String::new();
        reader.read_line(&mut resp).unwrap();
        Some(serde_json::from_str(&resp).unwrap())
    };

    let init = rpc(json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {
            "protocolVersion": "2025-03-26",
            "capabilities": {},
            "clientInfo": { "name": "integration-test", "version": "1.0" }
        }
    }))
    .unwrap();
    assert_eq!(init["result"]["serverInfo"]["name"], "spotbeam");
    assert_eq!(init["result"]["protocolVersion"], "2025-03-26");

    rpc(json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));

    let ping = rpc(json!({ "jsonrpc": "2.0", "id": 2, "method": "ping" })).unwrap();
    assert_eq!(ping["result"], json!({}));

    let tools = rpc(json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/list" })).unwrap();
    let names: Vec<&str> = tools["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    for expected in [
        "capture_screen",
        "capture_region_interactive",
        "get_latest_capture",
        "get_capture",
        "list_captures",
        "clear_captures",
        "get_config",
        "configure_hotkeys",
    ] {
        assert!(names.contains(&expected), "Missing MCP tool: {expected}");
    }

    let got = rpc(json!({
        "jsonrpc": "2.0",
        "id": 4,
        "method": "tools/call",
        "params": {
            "name": "get_capture",
            "arguments": { "capture_id": cap_id, "include_context_image": true }
        }
    }))
    .unwrap();
    assert_eq!(got["result"]["isError"], false);
    let images: Vec<&Value> = got["result"]["content"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["type"] == "image")
        .collect();
    assert_eq!(images.len(), 2);
    for im in images {
        assert_eq!(im["mimeType"], "image/png");
        let raw = BASE64.decode(im["data"].as_str().unwrap()).unwrap();
        assert!(image::load_from_memory(&raw).is_ok());
    }

    let res_list = rpc(json!({ "jsonrpc": "2.0", "id": 5, "method": "resources/list" })).unwrap();
    let uris: Vec<&str> = res_list["result"]["resources"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["uri"].as_str().unwrap())
        .collect();
    assert!(uris.contains(&"spotbeam://captures/latest"));

    let res_read = rpc(json!({
        "jsonrpc": "2.0",
        "id": 6,
        "method": "resources/read",
        "params": { "uri": "spotbeam://captures/latest" }
    }))
    .unwrap();
    let blob = BASE64
        .decode(res_read["result"]["contents"][0]["blob"].as_str().unwrap())
        .unwrap();
    let decoded = image::load_from_memory(&blob).unwrap();
    assert_eq!((decoded.width(), decoded.height()), (400, 300));

    let cfg_resp = rpc(json!({
        "jsonrpc": "2.0",
        "id": 7,
        "method": "tools/call",
        "params": { "name": "get_config", "arguments": {} }
    }))
    .unwrap();
    assert_eq!(cfg_resp["result"]["isError"], false);
    assert!(cfg_resp["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("Ctrl+Alt+S"));

    drop(stdin);
    let status = mcp.wait().unwrap();
    assert!(status.success());

    // Test install-plugin into a temp directory
    let plugin_td = TempDir::new().unwrap();
    let install = Command::new(spotbeam_bin())
        .args(["install-plugin", "--dir"])
        .arg(plugin_td.path())
        .env("SPOTBEAM_CONFIG_DIR", config_td.path())
        .output()
        .unwrap();
    assert!(install.status.success());
    assert!(plugin_td.path().join("plugin.json").is_file());
    assert!(plugin_td.path().join("mcp_config.json").is_file());
    assert!(plugin_td.path().join("hooks.json").is_file());
    assert!(plugin_td.path().join("assets/logo.svg").is_file());
    assert!(plugin_td.path().join("rules/AGENTS.md").is_file());

    let pjson: Value =
        serde_json::from_str(&fs::read_to_string(plugin_td.path().join("plugin.json")).unwrap())
            .unwrap();
    assert_eq!(pjson["name"], "spotbeam");

    assert_eq!(clear_captures(true).unwrap(), 1);
}
