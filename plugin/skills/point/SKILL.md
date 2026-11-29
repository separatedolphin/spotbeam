---
name: point
description: >-
  Open Spotbeam's native Point & Highlight overlay right from the Antigravity
  chat box so the user can click a spot or drag a box (with an optional note)
  and send both a zoomed crop and annotated context view. Triggered by the
  /point slash command.
---

# Spotbeam Point & Highlight (`/point`)

When this skill is invoked:

1. Immediately call `capture_region_interactive(point_overlay=true)` on `spotbeam_mcp`.
2. If the user cancels the overlay, acknowledge briefly and stop.
3. Once the capture is returned, use **Image 1** (zoomed crop) for fine text and UI details and **Image 2** (annotated full context) to understand where the pointed element sits within the window or screen.
4. Answer any question included after `/point` and/or in the capture's `user_note`. If no question was provided, briefly describe what the user pointed to and ask how they'd like to proceed.
