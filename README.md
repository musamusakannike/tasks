# Codiac Tasks

A lightweight, local-first, gamified productivity desktop app built in pure **Rust + Slint**.

> **Tasks come first, the game sits on top.** Capture tasks in under 2 seconds, stay focused with a built-in Pomodoro timer, and earn XP, levels, cosmic ranks, streaks, daily quests, and achievements for real work.

---

## Screenshots

| Today & Daily Quests (Deep Space Dark) | Focus Timer & Stats |
| :---: | :---: |
| *Screenshot placeholder — Today view with Quick Add chips, Daily Goal ring, and Quest cards* | *Screenshot placeholder — Pomodoro focus ring, 7/30-day XP bar chart, and completion heatmap* |

---

## Features

### Task Core
- **Always-visible Quick Add** with live inline parsing and colored token chips:
  - `!1`–`!4` priority, `#project`, `~30m` / `~1h30m` estimate, `@s`/`@m`/`@l` effort, and natural dates/times (`today`, `tomorrow`, `mon`–`sun`, `in 3d`, `3pm`, `14:30`).
- **Global Quick Capture** (`Cmd+Shift+Space` on macOS, `Cmd+N` in-app) opens a floating capture overlay.
- **Views:** Today (Overdue / Today / collapsible Done today), Upcoming (grouped by due date), Projects (with open-task counts and color dots), and All Tasks with instant search (`Cmd+F`) and status filters.
- **Detail Drawer:** Notes, priority, effort multiplier, due date, recurrence (`Daily`, `Weekdays`, `Weekly`, `Monthly`, `Every N days`), project assignment, and subtasks.
- **Undo & Reorder:** Move tasks up/down and 5-second Undo toast for task completion and deletion.
- **Desktop Integration:** Menu bar / tray icon with close-to-tray while focusing, native desktop notifications, and optional synthesized sound chimes.

### Gamification Layer (All constants in [`balance.rs`](crates/core/src/balance.rs))
- **Append-only XP Ledger:** Un-completing a task appends an exact negative reversal entry so totals never drift.
- **XP Formula:** Base by priority (`P1=50`, `P2=35`, `P3=20`, `P4=10`) × effort (`S 1.0`, `M 1.5`, `L 2.0`) + on-time bonus (`+10%`) + streak bonus (`+2%/day`, capped `+25%`). Subtasks award flat `+5 XP`.
- **Anti-Spam:** Soft daily cap at 400 XP (50% beyond), and tasks completed within 10s of creation earn 25% XP.
- **Levels & Cosmic Ranks:** `xp_to_next(level) = round(100 * level^1.4)`, progressing from **Stargazer** → **Navigator** → **Pathfinder** → **Voyager** → **Astronomer** → **Constellation** → **Nova** → **Supernova** → **Cosmic Legend**.
- **Streaks & Freezes:** Configurable daily goal (1–10) and day-start hour (default 4 AM). Earn 1 streak freeze every 7-day streak (max 2), auto-consumed on a missed day.
- **Daily Quests:** 3 deterministic daily quests seeded from the calendar date.
- **25 Achievements:** Defined in [`achievements.json`](crates/core/data/achievements.json) with Common / Rare / Epic / Legendary rarities, including hidden badges (`Early Bird`, `Night Owl`, `Comeback`).
- **Focus Timer:** Pomodoro (`25/5/15` configurable), linkable to any task. Awards `1 XP/min + 10 XP` on completion (0 XP if abandoned before 50%).
- **Stats Page:** 7/30-day XP bar chart, 35-day completion heatmap, streak KPIs, and per-project progress bars.

---

## Keyboard Shortcuts

| Shortcut | Action |
| :--- | :--- |
| `Cmd+Shift+Space` | Global Quick Capture (macOS) |
| `Cmd+N` | Open Quick Capture modal |
| `Cmd+K` | Open Command Palette |
| `Cmd+F` | Search All Tasks |
| `Cmd+Z` | Undo last complete / delete |
| `Cmd+,` | Open Settings |
| `J` / `K` or `↓` / `↑` | Select next / previous open task |
| `Space` | Complete / un-complete selected task |
| `E` | Edit selected task in Detail Drawer |
| `F` | Start Focus Timer on selected task |
| `Esc` | Dismiss modal or close Detail Drawer |

---

## Architecture

```
codiac-tasks/
  Cargo.toml                  # Cargo workspace + release profile (LTO fat, strip, panic=abort)
  crates/
    core/                     # Pure Rust domain logic (no UI deps, injected clock, unit-tested)
    storage/                  # Local SQLite via rusqlite (bundled) + PRAGMA user_version migrations
    app/                      # Slint UI (.slint design system) + AppController + worker thread
  packaging/macos/            # Info.plist, icon.png, icon.icns, build.sh (.app/.dmg/.zip)
  .github/workflows/          # ci.yml (fmt/clippy/test) & release.yml (universal macOS DMG)
  DECISIONS.md                # Architectural & product decision log
```

---

## Build & Run Locally

Requires Rust (stable):

```bash
cargo run -p codiac-tasks
```

Run formatting, lints, and unit tests:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

---

## Release Process (macOS, Linux, Windows)

Tagging a version triggers `.github/workflows/release.yml` across `macos-latest`, `ubuntu-latest`, and `windows-latest`:

```bash
git tag v0.1.1
git push origin v0.1.1
```

The workflow builds and publishes a unified GitHub Release containing:
- **macOS (Universal — Apple Silicon + Intel):** `Codiac-Tasks-<ver>-macos-universal.dmg` and `.zip`
- **Linux (`x86_64`):** `Codiac-Tasks-<ver>-linux-x86_64.deb` (Debian/Ubuntu) and `.tar.gz` (portable + `install.sh`)
- **Windows (`x86_64`):** `Codiac-Tasks-<ver>-windows-x86_64.zip` (portable `codiac-tasks.exe`)

---

## Installation Notes

### macOS (Unsigned / Ad-hoc Signed)
Because releases are ad-hoc signed without a paid Apple Developer ID, macOS Gatekeeper may warn on first launch. Open using either method:
- **Option 1 (Finder):** Right-click `Codiac Tasks.app` → **Open** → **Open**.
- **Option 2 (Terminal):** Clear the quarantine attribute:
  ```bash
  xattr -dr com.apple.quarantine "/Applications/Codiac Tasks.app"
  ```

### Linux (`x86_64`)
- **Debian / Ubuntu (`.deb`):**
  ```bash
  sudo apt install ./Codiac-Tasks-0.1.1-linux-x86_64.deb
  ```
- **Portable archive (`.tar.gz`):** Extract and run `./codiac-tasks`, or run `./install.sh` to install to `~/.local/bin` and register the desktop entry.

### Windows (`x86_64`)
- Extract `Codiac-Tasks-0.1.1-windows-x86_64.zip` and run `codiac-tasks.exe`. If Windows SmartScreen prompts on an unsigned binary, click **More info** → **Run anyway**.

---

## Performance Budgets & Audit

| Metric | Target Budget | Design / Measured Status |
| :--- | :--- | :--- |
| Cold start | `< 500 ms` | Pure native Rust binary + local SQLite + zero webview/JS runtime |
| Idle RAM | `< 80 MB` | Native Slint (`winit` + `femtovg`) with zero Chromium/WebView overhead |
| Idle CPU | `~0%` | Zero always-running animation loops; timers run only during active Focus, 900 ms XP float, 2.2 s confetti burst, or 5 s toast |
| Per-arch release binary | `< 20 MB` | **17 MB (`arm64`) / 18 MB (`x86_64`)** measured on `v0.1.0` CI (`Codiac-Tasks-0.1.0-macos-universal.dmg`: **19 MB**, `.zip`: **18 MB**) |
