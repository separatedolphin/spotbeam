---
name: capture
description: >-
  Quickly capture a region, window, or full screen via Spotbeam right from the
  Antigravity chat box and inspect it immediately. Triggered by the /capture
  slash command.
---

# Spotbeam Quick Capture (`/capture`)

When this skill is invoked:

1. Check if the user passed `full` or asked for the entire screen (e.g., `/capture full`).
   - If so, call `capture_screen(interactive=false)` on `spotbeam_mcp`.
   - Otherwise, call `capture_screen(interactive=true)` on `spotbeam_mcp` so the native Selection / Window / Screen picker opens immediately.
2. If the user cancels the capture, acknowledge briefly and stop.
3. Once the image is returned, visually inspect it:
   - If the user included a question or instruction after `/capture`, answer or act on it directly using the captured screenshot.
   - If the user sent bare `/capture` with no question, briefly summarize what you see and ask what they'd like help with.
