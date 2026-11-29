# Spotbeam

Spotlight any spot on your screen and beam it straight into Antigravity.

## Features

- **Live Chat-Box Indicator**: Open **Overview → Plugins → Spotbeam** (or **`+` → Spotbeam**) to see a live `🎯 spotbeam` chip above your chat box whenever new captures are queued, with thumbnails and quick dismiss/re-attach controls.
- **Slash Commands**: Type `/capture` (or `/capture full`) for an immediate screen/window/region capture, or `/point` to drop a target reticle or highlight box with an optional note.
- **Global Hotkeys**: Press `Ctrl+Alt+S` (Quick Capture) or `Ctrl+Alt+A` (Point & Highlight) anywhere on your desktop; captures attach automatically to your next Antigravity message.
- **On-Demand**: Ask *"look at my screen"* or *"change my Spotbeam hotkey to Super+Shift+A"* anytime.

## Requirements

- **Linux** (`x86_64` / `aarch64`) with Wayland (`xdg-desktop-portal`) or wlroots/X11. *(macOS and Windows support is tracked in [#3](https://github.com/separatedolphin/spotbeam/issues/3).)*
- On first launch, the plugin automatically downloads and verifies the `spotbeam` binary if it isn't already installed.

To also bind global desktop hotkeys (`Ctrl+Alt+S` / `Ctrl+Alt+A`), ask Antigravity to configure your Spotbeam hotkeys or run:

```bash
curl -fsSL https://raw.githubusercontent.com/separatedolphin/spotbeam/main/install.sh | sh
```
