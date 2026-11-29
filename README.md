<p align="center">
  <img src="plugin/assets/logo.svg" alt="Spotbeam logo" width="112" height="112" />
</p>

<h1 align="center">Spotbeam</h1>

<p align="center">
  <strong>Spotlight any spot on your screen and beam it straight into Antigravity.</strong>
</p>

<p align="center">
  A native Rust <strong>Antigravity plugin</strong> that combines a zero-dependency MCP stdio server, a native Wayland/X11 Point &amp; Highlight overlay, configurable global hotkeys, and a sub-5ms <code>PreInvocation</code> hook that automatically attaches what you pointed at to your next Antigravity message.
</p>

<p align="center">
  <a href="https://github.com/separatedolphin/spotbeam/actions/workflows/ci.yml"><img src="https://github.com/separatedolphin/spotbeam/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue.svg" alt="MIT License"></a>
  <img src="https://img.shields.io/badge/built%20with-Rust-orange.svg" alt="Built with Rust">
  <img src="https://img.shields.io/badge/Antigravity-Plugin-ef4444.svg" alt="Antigravity Plugin">
</p>

---

## Why Spotbeam?

When you're debugging a UI glitch, reading a chart, or staring at an error dialog, describing where to look wastes time. **Spotbeam** gives [Antigravity](https://antigravity.google) direct visual context in two effortless flows:

1. **Hotkey → Point or Select → Automatically in Antigravity Context**
   - Press **`Ctrl+Alt+S`** *(Quick Capture)* to grab a region, active window, or monitor using your desktop's native Wayland portal selector.
   - Press **`Ctrl+Alt+A`** *(Point & Highlight)* to open Spotbeam's native Rust overlay on your window or screen:
     - **Click** a spot to drop a coral target reticle → saves a **zoomed crop** around that point **plus** an **annotated full-context view** showing where you pointed.
     - **Click & drag** to highlight a sub-region → saves both the **untouched crisp crop** and the **annotated context view**.
     - **Type an optional note** right in the toolbar and press **Enter** (`Esc` cancels, right-click resets).
   - Switch to Antigravity and simply ask *"Why is this misaligned?"* — Spotbeam's `PreInvocation` hook automatically attaches the capture to your prompt so Antigravity inspects it immediately, with no copy-pasting or explaining.

2. **Live Chat-Box Context Indicator (Antigravity MCP App)**
   - Open the **Spotbeam** side panel in your conversation (**Overview → Plugins → Spotbeam**, side panel **`+` → Spotbeam**, or ask *"Open the Spotbeam panel"*).
   - Whenever you take a capture with a hotkey (or from the panel), Spotbeam detects the new pending capture within ~1 second and calls `updateModelContext` so a clean **`🎯 spotbeam`** context chip (or **`🎯 spotbeam (N)`** for multiple captures) appears right above the current chat box composer — even if you switch to another side-panel tab.
   - Preview thumbnails of queued captures, dismiss individual captures, or re-queue recent captures directly to your next message; the chip automatically clears once your message is sent or dismissed.

3. **Chat Slash Commands (`/capture`, `/point`) & On-Demand Screen Context**
   - Type **`/capture`** (or **`/capture full`**) or **`/point`** directly in the Antigravity chat box to launch a quick capture or Point & Highlight overlay without opening the side panel.
   - Or simply say *"look at my screen"*, *"what's on my screen?"*, or *"let me point to something on screen"* anytime — Antigravity calls `spotbeam_mcp` directly over stdio and receives full visual context via MCP `ImageContent`.

## How It Works

```mermaid
flowchart LR
    HK["Global Hotkey<br/>(Ctrl+Alt+S / Ctrl+Alt+A)"] --> Portal["Native XDG Portal<br/>(pure Rust zbus D-Bus)"]
    Portal --> Overlay["Native Point & Highlight Overlay<br/>(winit + softbuffer + tiny-skia)"]
    Overlay --> Store["Locked Local Capture Store<br/>~/.cache/spotbeam/state.json"]
    Store --> Hook["Antigravity PreInvocation Hook<br/>(spotbeam hook, ~2ms)"]
    Hook --> AGY["Antigravity Agent"]
    AGY <--> MCP["Spotbeam MCP Server<br/>(spotbeam mcp over stdio)"]
    MCP <--> Store
    MCP --> Portal
```

## Native Rust Architecture

Spotbeam compiles to a **single ~7 MB standalone binary** with zero Python, Node, or GTK `-dev` build dependencies:

| Capability | Native Implementation |
| --- | --- |
| Screenshot capture | Pure-Rust D-Bus (`zbus`) → `org.freedesktop.portal.Screenshot` (Wayland/GNOME/KDE) with `grim`/`slurp`/`maim`/`scrot` fallbacks |
| Point & Highlight overlay | Native Wayland & X11 window (`winit` + `softbuffer` + `tiny-skia` SIMD 2D + embedded `noto-sans-mono-bitmap`) |
| Desktop notifications | Pure-Rust D-Bus (`zbus`) → `org.freedesktop.Notifications` with image thumbnail preview |
| Image cropping & callouts | Pure-Rust `image` (Lanczos3) + `tiny-skia` anti-aliased reticles & spotlight scrims |
| MCP server & lifecycle hook | Pure-Rust JSON-RPC 2.0 stdio server (`spotbeam mcp`) & `PreInvocation` hook (`spotbeam hook`) |
| State locking | Native `flock` (`fs2`) + atomic temp-file renames |

---

## Installation (Antigravity Plugin)

### Prerequisites

- **Linux** (tested on Ubuntu GNOME 46 Wayland; supports any XDG Desktop Portal environment, plus wlroots/X11 fallbacks)
- **Rust toolchain** (`1.80+`, install via [rustup.rs](https://rustup.rs))

### Quick Install (Single Command)

Install the prebuilt Linux release binary (`x86_64` or `aarch64`), verify its SHA-256 checksum, register the Antigravity plugin bundle (`~/.gemini/config/plugins/spotbeam`), and sync your desktop hotkeys in one command:

```bash
curl -fsSL https://raw.githubusercontent.com/separatedolphin/spotbeam/main/install.sh | sh
```

Optional installer flags (pass via `sh -s -- ...`):
- `--no-hotkeys` — skip syncing GNOME desktop shortcuts
- `--install-dir /custom/bin` — install binary to a custom directory (default `~/.local/bin`)
- `--version v0.2.0` — pin a specific release tag
- `--from-source` — build from source with `cargo`

### Other Install Methods

- **Debian / Ubuntu (`.deb`)**: Download `spotbeam_*_amd64.deb` or `spotbeam_*_arm64.deb` from [GitHub Releases](https://github.com/separatedolphin/spotbeam/releases), then run:
  ```bash
  sudo dpkg -i spotbeam_*.deb
  spotbeam install-plugin --sync-hotkeys
  ```
- **Build from source** (requires Rust `1.80+`):
  ```bash
  git clone https://github.com/separatedolphin/spotbeam.git
  cd spotbeam
  cargo install --path . --locked
  spotbeam install-plugin --sync-hotkeys
  ```
- **Install directly via Antigravity CLI (`agy`)** (using the portable Marketplace bundle in [`plugin/`](plugin/)):
  ```bash
  git clone https://github.com/separatedolphin/spotbeam.git
  agy plugin install ./spotbeam/plugin
  ```
- **GitHub Package (OCI / GHCR)**:
  ```bash
  docker pull ghcr.io/separatedolphin/spotbeam:latest
  ```

That's it! Antigravity automatically discovers the **Spotbeam** plugin (including its MCP server `spotbeam_mcp`, live side-panel MCP App, `/capture` & `/point` slash commands, `PreInvocation` hook, rules, and icon) — no restart required.

Verify everything is ready:

```bash
spotbeam status
```

---

## Configurable Hotkeys

Spotbeam stores its configuration at `~/.config/spotbeam/config.toml` (override with `SPOTBEAM_CONFIG_DIR`).

### Option 1 — Configure via CLI

Shortcuts accept human-friendly syntax (`Ctrl+Alt+S`, `Super+Shift+P`, `Alt+F12`) or GNOME syntax (`<Control><Alt>s`):

```bash
# View configured and active desktop shortcuts
spotbeam hotkeys show

# Change shortcuts and apply them to GNOME immediately
spotbeam hotkeys set --quick "Super+Shift+S" --point "Super+Shift+A"

# Enable one-click instant commit in the Point & Highlight overlay (skip pressing Enter)
spotbeam hotkeys set --point-quick-commit true

# Remove only Spotbeam's GNOME custom shortcuts
spotbeam hotkeys uninstall
```

### Option 2 — Ask Antigravity Directly

Because Spotbeam exposes `get_config` and `configure_hotkeys` via MCP, you can simply tell Antigravity:

> *"Change my Spotbeam point hotkey to Super+Shift+A"*

### Option 3 — Edit `~/.config/spotbeam/config.toml`

```toml
[hotkeys]
quick_capture = "Ctrl+Alt+S"
point_capture = "Ctrl+Alt+A"
point_quick_commit = false

[capture]
auto_attach_ttl_seconds = 900
max_captures = 30
max_dimension = 1920
point_crop_width = 640
point_crop_height = 440
keep_portal_copy = false
notify = true
```

After editing the file manually, apply your changes to your desktop with:

```bash
spotbeam hotkeys sync
```

> **Hyprland / Sway / non-GNOME desktops:** `spotbeam hotkeys sync` automatically prints ready-to-paste `bind` / `bindsym` lines matching your `config.toml` shortcuts.

---

## MCP Tools & Resources

Spotbeam implements the Model Context Protocol (`2024-11-05`, `2025-03-26`, `2025-06-18`) over stdio (`spotbeam mcp`):

| Tool | Description |
| --- | --- |
| `capture_screen` | Capture the screen right now (`interactive=false` for full screen, `interactive=true` for region/window/screen selector). |
| `capture_region_interactive` | Prompt the user interactively; set `point_overlay=true` to launch the Point & Highlight overlay. |
| `get_latest_capture` | Fetch the most recent capture(s) with cropped + annotated context images. |
| `get_capture` | Fetch a specific capture by `capture_id` (used automatically by the `PreInvocation` hook). |
| `list_captures` | List cached capture metadata (IDs, timestamps, modes, notes, pending status). |
| `clear_captures` | Acknowledge pending hotkey captures, or delete cached files with `delete_files=true`. |
| `get_config` | Inspect `~/.config/spotbeam/config.toml` and active desktop hotkeys. |
| `configure_hotkeys` | Update shortcuts in `config.toml` and sync them to the desktop immediately. |
| `open_spotbeam_panel` | Open the live Spotbeam MCP App side panel (`aux_pane`) that watches for hotkey captures and surfaces a context chip above the current chat box. |

**MCP Resources:**
- `ui://spotbeam/context-panel.html` — Bundled single-file MCP App (`text/html;profile=mcp-app`) for the live side panel & chat-box context indicator
- `spotbeam://captures/latest` — Latest captured image (`image/png` blob)
- `spotbeam://captures/<capture_id>` — Specific captured image by ID
- `spotbeam://captures/<capture_id>/context` — Annotated full window/screen context image for a point or region capture

---

## CLI Reference

```bash
spotbeam capture [--full] [--note TEXT] [--no-notify]
spotbeam point   [--full] [--quick] [--no-notify]
spotbeam hotkeys [show | set | sync | uninstall]
spotbeam config  [path | show | init]
spotbeam list    [--limit N] [--pending]
spotbeam clear   [--delete]
spotbeam status
spotbeam install-plugin [--dir PATH] [--sync-hotkeys]
spotbeam mcp
spotbeam hook
```

### Environment Variable Overrides

- `SPOTBEAM_CONFIG_DIR` — Override config directory (default `$XDG_CONFIG_HOME/spotbeam`)
- `SPOTBEAM_CACHE_DIR` — Override capture cache directory (default `$XDG_CACHE_HOME/spotbeam`)
- `SPOTBEAM_AUTO_ATTACH_TTL_SECONDS` — Override hook auto-attach expiry window
- `SPOTBEAM_MAX_CAPTURES` — Override maximum retained captures
- `SPOTBEAM_MAX_DIMENSION` — Override max MCP image dimension
- `SPOTBEAM_KEEP_PORTAL_COPY=1` — Keep original files written by `xdg-desktop-portal`

---

## Roadmap

- [ ] Native XDG GlobalShortcuts portal (`org.freedesktop.portal.GlobalShortcuts`) backend for Wayland compositors beyond GNOME
- [ ] KDE Plasma shortcut registration (`kwriteconfig6` / `kglobalaccel`)
- [ ] macOS (`ScreenCaptureKit`) and Windows (`Windows.Graphics.Capture`) backends
- [ ] Multi-point / freehand callout annotations in the overlay
- [ ] Manage recent captures (delete individual captures or clear capture history) directly from the Spotbeam plugin UI
- [ ] Getting Started guide showing how to use Spotbeam in Antigravity with step-by-step UI screenshots

## Contributing

Contributions, bug reports, and ideas for additional desktop environments or OS backends are very welcome! Please read [CONTRIBUTING.md](CONTRIBUTING.md) and our [Code of Conduct](CODE_OF_CONDUCT.md) before opening a pull request.

## License

MIT — see [LICENSE](LICENSE).
