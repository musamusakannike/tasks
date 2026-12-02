# Architectural & Design Decisions

This log records autonomous engineering and product decisions made while building **Codiac Tasks**.

## 1. UI Toolkit & Renderer
- **Decision:** Pure Rust with **Slint 1.19**, explicitly enabling `backend-winit`, `renderer-femtovg`, and `renderer-software` (`default-features = false` to exclude Qt and keep release binaries small).
- **Rationale:** `winit` + `femtovg` provides GPU-accelerated vector rendering (smooth gradients, crisp typography, 60 fps confetti/progress animations) on macOS with automatic fallback to `renderer-software` if OpenGL/Metal context creation fails in headless or VM environments.

## 2. Storage & Game State Integrity
- **Decision:** Local SQLite via `rusqlite` (`bundled` feature) with migrations tracked via `PRAGMA user_version`. All XP totals and levels are derived from an append-only `xp_ledger` table.
- **Rationale:** Bundled SQLite cross-compiles cleanly for both `aarch64-apple-darwin` and `x86_64-apple-darwin` without relying on system SQLite versions. An append-only ledger guarantees that un-completing a task appends an exact negative reversal entry and totals can never drift.

## 3. Threading & Idle CPU Budget
- **Decision:** A dedicated background worker thread owns the SQLite connection and receives typed commands via an `mpsc` channel. Results are pushed back to the Slint UI thread via `slint::invoke_from_event_loop`.
- **Rationale:** Keeps the UI thread 100% non-blocking. No always-running animation loops: Slint timers are only started when an active focus session, toast countdown, floating XP animation, or level-up confetti burst is running, and stopped immediately on completion so idle CPU remains ~0%.

## 4. Typography & Assets
- **Decision:** Bundle Inter v4.1 static TTFs (Regular 400, Medium 500, SemiBold 600, Bold 700), a custom Lucide-style 1.5 px stroke SVG icon set, cosmic SVG empty-state illustrations, and tiny synthesized WAV chimes.
- **Rationale:** Guarantees identical visual polish across macOS/Linux/Windows with zero external network dependencies and under 2 MB total asset footprint.

## 5. Window Chrome
- **Decision:** Use the native OS title bar for v1.
- **Rationale:** Ensures rock-solid macOS drag, close, minimize, zoom, and multi-monitor behavior without fragile custom hit-testing.

## 6. Packaging & Code Signing
- **Decision:** Universal macOS binary via `lipo` combining `aarch64-apple-darwin` and `x86_64-apple-darwin`, bundled into `Codiac Tasks.app` and packaged into `.dmg` (`hdiutil UDZO`) and `.zip` (`ditto`). Ad-hoc signed by default with clearly marked hooks for Developer ID signing and notarization via GitHub Secrets.
