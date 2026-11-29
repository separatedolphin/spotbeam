# Contributing to Spotbeam

Thanks for your interest in contributing to **Spotbeam**! We welcome bug reports, feature requests, documentation improvements, new desktop/OS capture backends, and pull requests.

## Development Setup

### Prerequisites

- **Rust** (stable toolchain with `rustfmt` and `clippy`, installed via [rustup.rs](https://rustup.rs))
- **Linux desktop** (Wayland or X11) for testing interactive capture and the native overlay

No C `-dev` headers (such as `libgtk-4-dev`) are required to build Spotbeam — D-Bus, Wayland client loading, 2D rendering, and image processing are all pure Rust or loaded dynamically at runtime.

### Clone, Build, and Test

```bash
git clone https://github.com/separatedolphin/spotbeam.git
cd spotbeam

# Format check, strict Clippy lints, and integration tests
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test

# Build optimized release binary
cargo build --release
```

### Testing Your Local Build in Antigravity

Point the Antigravity plugin directly at your local release binary:

```bash
./target/release/spotbeam install-plugin --sync-hotkeys
./target/release/spotbeam status
```

To test the hook or MCP server in isolation without touching your real capture cache or config, override both directories:

```bash
SPOTBEAM_CACHE_DIR=/tmp/sb-cache SPOTBEAM_CONFIG_DIR=/tmp/sb-cfg ./target/release/spotbeam status
```

## Project Layout

```text
src/
├── main.rs        # CLI entrypoint (clap subcommands)
├── lib.rs         # Public library exports for integration tests
├── config.rs      # ~/.config/spotbeam/config.toml & hotkey parser/normalizer
├── store.rs       # fs2 file-locked atomic state.json, pruning, TTL claiming
├── imaging.rs     # Coordinate mapping, tiny-skia callout rendering, MCP base64 encoding
├── portal.rs      # Pure-Rust zbus client for org.freedesktop.portal.Screenshot + CLI fallbacks
├── notify.rs      # Pure-Rust zbus client for org.freedesktop.Notifications
├── hotkeys.rs     # Desktop hotkey syncing (GNOME gsettings + Hyprland/Sway snippets)
├── overlay.rs     # Native Wayland/X11 Point & Highlight window (winit + softbuffer + tiny-skia)
├── workflows.rs   # Shared capture & point workflows used by CLI/hotkeys and MCP tools
├── mcp.rs         # Pure-Rust MCP JSON-RPC 2.0 stdio server
├── hook.rs        # Antigravity PreInvocation lifecycle hook
└── plugin.rs      # Built-in Antigravity plugin installer (`spotbeam install-plugin`)
plugin/
└── assets/
    └── logo.svg   # Vector plugin icon embedded into the binary
tests/
└── integration.rs # Unit & real-subprocess tests for hook, MCP stdio, imaging, and hotkeys
```

## Coding Standards

- Run `cargo fmt` before committing.
- Keep `cargo clippy --all-targets -- -D warnings` completely clean.
- Prefer pure-Rust crates and runtime-loaded system interfaces over requiring C development headers.
- Keep `spotbeam hook` fast — it runs on every Antigravity `PreInvocation`, so avoid network calls, heavy allocations, or D-Bus connections in the hook fast path when no captures are pending.
- Add or update tests in `tests/integration.rs` for any new CLI flags, MCP tools, config options, or hotkey syntax formats.

## Adding New Desktop or OS Backends

- **Screenshot capture**: Extend `src/portal.rs` with platform-specific `#[cfg(target_os = "...")]` modules while preserving `CaptureError::Cancelled` semantics when the user hits `Esc`.
- **Global hotkeys**: Extend `src/hotkeys.rs` to detect the target desktop (e.g., KDE Plasma `kglobalaccel`, XDG `org.freedesktop.portal.GlobalShortcuts`, macOS, Windows) while keeping `config.toml` as the single source of truth.

## Pull Request Checklist

- [ ] `cargo fmt --check` passes
- [ ] `cargo clippy --all-targets -- -D warnings` passes
- [ ] `cargo test` passes
- [ ] `README.md` is updated if you added or changed CLI flags, config keys, or MCP tools
- [ ] Commit messages are clear and concise

## Code of Conduct

This project follows the [Contributor Covenant Code of Conduct](CODE_OF_CONDUCT.md).
