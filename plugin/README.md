# Spotbeam — Antigravity Plugin

Spotlight any spot on your screen and beam it straight into Antigravity.

## Platform Support & Prerequisites

- **OS**: Linux (`x86_64` and `aarch64`) — tested on Ubuntu GNOME Wayland via `xdg-desktop-portal`, with wlroots (`grim`/`slurp`) and X11 (`maim`/`scrot`) fallbacks. *(macOS and Windows support is tracked in [#3](https://github.com/separatedolphin/spotbeam/issues/3).)*
- **Zero-config bootstrap**: On first launch in Antigravity, the bundled launcher automatically downloads and SHA-256-verifies the native Rust `spotbeam` release binary into the plugin data directory (or reuses an existing `spotbeam` binary if already installed on your system).

## What's Included

- **Live Chat-Box Context Indicator (MCP App)**: Open the **Spotbeam** side panel (`Overview → Plugins → Spotbeam` or side panel `+ → Spotbeam`) to watch for hotkey captures and automatically display a live `🎯 spotbeam` context chip above your current chat box whenever new captures are ready.
- **Chat Slash Commands**:
  - `/capture` (or `/capture full`) — Capture a region, window, or full screen right from the chat box and inspect it immediately.
  - `/point` — Launch Spotbeam's native Point & Highlight overlay right from the chat box to drop a reticle or drag a box (with an optional note), returning both a zoomed crop and an annotated full-context view.
- **On-Demand MCP Tools** (`spotbeam_mcp`): `capture_screen`, `capture_region_interactive`, `get_capture`, `get_latest_capture`, `list_captures`, `clear_captures`, `get_config`, `configure_hotkeys`, and `open_spotbeam_panel`.
- **Automatic `PreInvocation` Hook**: Hotkey captures are atomically attached to your next Antigravity message with no copy-pasting required.

## Optional: Global Desktop Hotkeys

To bind system-wide hotkeys (`Ctrl+Alt+S` for Quick Capture, `Ctrl+Alt+A` for Point & Highlight) on GNOME or print compositor bindings for Hyprland/Sway, either ask Antigravity *"Show my Spotbeam hotkey configuration"* / *"Change my Spotbeam point hotkey to Super+Shift+A"*, or run:

```bash
curl -fsSL https://raw.githubusercontent.com/separatedolphin/spotbeam/main/install.sh | sh
```
