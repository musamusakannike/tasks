# Codiac Tasks

A lightweight, local-first, gamified productivity desktop app built in pure Rust + Slint.

> **Tasks come first, the game sits on top.** Capture tasks in under 2 seconds, stay focused with a built-in Pomodoro timer, and earn XP, levels, cosmic ranks, streaks, daily quests, and achievements for real work.

## Features
- **Fast Task Core:** Always-visible Quick Add with live inline parsing (`!1`–`!4`, `#project`, `~30m`, `today`, `tomorrow`, `mon`, `in 3d`, `3pm`), global floating Quick Add hotkey (`Cmd+Shift+Space`), Projects, Subtasks, Recurrence, Today / Upcoming / Projects / All views, Search (`Cmd+F`), Command Palette (`Cmd+K`), and 5-second Undo.
- **Gamification Layer:** Append-only XP ledger, anti-spam protection, cosmic rank progression (Stargazer → Cosmic Legend), daily streaks with auto-applied streak freezes, 3 deterministic daily quests, ~25 achievements (including hidden ones), Focus Pomodoro timer, and Stats dashboard with XP charts & completion heatmap.
- **Native & Lightweight:** Pure Rust + Slint (`winit` + `femtovg`, software fallback), local SQLite storage, zero accounts, zero network calls, zero telemetry.

## Build & Run
```bash
cargo run -p codiac-tasks
```

Run tests, formatter, and lints:
```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

## Release Process (macOS Universal)
Tagging a release (e.g., `git tag v0.1.0 && git push origin v0.1.0`) triggers `.github/workflows/release.yml`, which:
1. Compiles `aarch64-apple-darwin` and `x86_64-apple-darwin` release binaries.
2. Merges them with `lipo` into a universal binary.
3. Assembles `Codiac Tasks.app`, ad-hoc signs it, and packages `.dmg` and `.zip` artifacts.
4. Publishes a GitHub Release with the universal `.dmg` and `.zip`.

## First Launch on macOS (Unsigned / Ad-hoc Signed)
Because releases are ad-hoc signed (no paid Apple Developer ID), macOS Gatekeeper may warn on first launch. To open:
- **Option 1:** Right-click `Codiac Tasks.app` → **Open** → **Open**.
- **Option 2:** Clear the quarantine attribute in Terminal:
  ```bash
  xattr -dr com.apple.quarantine "/Applications/Codiac Tasks.app"
  ```

## Performance Budgets
*(Measured against release builds — updated in M6)*
- Cold start: `< 500 ms`
- Idle RAM: `< 80 MB`
- Idle CPU: `~0%`
- Per-arch release binary: `< 20 MB`
