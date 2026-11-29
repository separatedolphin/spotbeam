<p align="center">
  <img src="plugin/assets/logo.svg" alt="Spotbeam logo" width="96" height="96" />
</p>

<h1 align="center">Spotbeam</h1>

<p align="center">
  <strong>Spotlight any spot on your screen and beam it straight into Antigravity.</strong>
</p>

<p align="center">
  An <a href="https://antigravity.google">Antigravity</a> plugin for instant visual context — global capture hotkeys, a Point &amp; Highlight overlay, a live chat-box context indicator, and <code>/capture</code> &amp; <code>/point</code> slash commands.
</p>

<p align="center">
  <a href="https://github.com/separatedolphin/spotbeam/actions/workflows/ci.yml"><img src="https://github.com/separatedolphin/spotbeam/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
  <a href="https://github.com/separatedolphin/spotbeam/releases"><img src="https://img.shields.io/github/v/release/separatedolphin/spotbeam" alt="Release"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue.svg" alt="MIT License"></a>
  <img src="https://img.shields.io/badge/Antigravity-Plugin-ef4444.svg" alt="Antigravity Plugin">
</p>

---

## Install

Requires **Linux** (Wayland via XDG Desktop Portal, or wlroots/X11).

```bash
curl -fsSL https://raw.githubusercontent.com/separatedolphin/spotbeam/main/install.sh | sh
```

This downloads the verified release binary, installs the Antigravity plugin, and syncs your desktop hotkeys. Antigravity picks up the plugin automatically — no restart required.

<details>
<summary>Other install options (.deb, agy CLI, Docker, or build from source)</summary>

- **Installer flags** (pass via `sh -s -- ...`): `--no-hotkeys`, `--install-dir <dir>`, `--version <tag>`, `--from-source`.
- **Debian / Ubuntu (`.deb`)**: Download from [GitHub Releases](https://github.com/separatedolphin/spotbeam/releases), then run:
  ```bash
  sudo dpkg -i spotbeam_*.deb
  spotbeam install-plugin --sync-hotkeys
  ```
- **Antigravity CLI (`agy`)**:
  ```bash
  git clone https://github.com/separatedolphin/spotbeam.git
  agy plugin install ./spotbeam/plugin
  ```
- **GitHub Package (GHCR)**:
  ```bash
  docker pull ghcr.io/separatedolphin/spotbeam:latest
  ```
- **Build from source** *(requires Rust 1.80+)*:
  ```bash
  git clone https://github.com/separatedolphin/spotbeam.git
  cd spotbeam
  cargo install --path . --locked
  spotbeam install-plugin --sync-hotkeys
  ```

</details>

---

## Using Spotbeam in Antigravity

- **Global Hotkeys**
  - **`Ctrl+Alt+S`** *(Quick Capture)* — Grab a region, window, or screen and queue it for your next Antigravity message.
  - **`Ctrl+Alt+A`** *(Point & Highlight)* — Click a spot to drop a target reticle or drag a box (with an optional note), saving both a zoomed crop and an annotated full-context view.
  - Switch back to Antigravity and ask your question — captures attach automatically to your next message.

- **Live Chat-Box Indicator**
  - Open **Overview → Plugins → Spotbeam** (or side panel **`+` → Spotbeam**) in a conversation.
  - Whenever you capture something, a **`🎯 spotbeam`** chip appears above your chat box composer and clears automatically once sent or dismissed.
  - Preview thumbnails, dismiss pending captures, or re-attach recent captures from the side panel.

- **Chat Slash Commands & Natural Language**
  - Type **`/capture`** (or **`/capture full`**) or **`/point`** directly in the chat box.
  - Or simply ask *"look at my screen"* or *"let me point to something on screen"*.

---

## Customizing Hotkeys

Ask Antigravity directly:

> *"Change my Spotbeam point hotkey to Super+Shift+A"*

Or use the CLI:

```bash
spotbeam hotkeys show
spotbeam hotkeys set --quick "Super+Shift+S" --point "Super+Shift+A"
spotbeam hotkeys set --point-quick-commit true   # commit on mouse release without Enter
spotbeam hotkeys uninstall
```

Settings live in `~/.config/spotbeam/config.toml`. On Hyprland, Sway, or other non-GNOME desktops, run `spotbeam hotkeys sync` to print ready-to-paste compositor bindings.

---

## CLI & Diagnostics

```bash
spotbeam status          # check environment, hotkeys, and pending queue
spotbeam capture [--full] [--note TEXT]
spotbeam point   [--full] [--quick]
spotbeam list    [--pending]
spotbeam clear   [--delete]
```

---

## Roadmap

- [ ] Native XDG GlobalShortcuts portal backend for Wayland compositors beyond GNOME ([#1](https://github.com/separatedolphin/spotbeam/issues/1))
- [ ] KDE Plasma shortcut registration ([#2](https://github.com/separatedolphin/spotbeam/issues/2))
- [ ] macOS and Windows support ([#3](https://github.com/separatedolphin/spotbeam/issues/3))
- [ ] Multi-point and freehand callout annotations in the overlay ([#4](https://github.com/separatedolphin/spotbeam/issues/4))
- [ ] Manage recent captures (delete / clear history) from the plugin UI ([#5](https://github.com/separatedolphin/spotbeam/issues/5))
- [ ] Getting Started guide with Antigravity UI screenshots ([#6](https://github.com/separatedolphin/spotbeam/issues/6))

## Contributing & License

Contributions and bug reports are welcome — see [CONTRIBUTING.md](CONTRIBUTING.md) and [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md). Licensed under the [MIT License](LICENSE).
