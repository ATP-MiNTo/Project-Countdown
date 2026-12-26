# Project Countdown

Windows hibernate and shutdown timer: Tauri 2, Rust, plain HTML/CSS/JS without Node.
`docs/DESIGN.md` is the approved design and wins over `docs/PRD.md`.

## Layout

- `crates/countdown-core`: timer state machine, time parser, settings, local server. No Windows or Tauri code; tested on Linux.
- `src-tauri`: the app. Windows calls live in `src/platform`.
- `ui`: the window.
- `homebase.json`, `scripts`: how HomeBase runs it.

## Commands

```sh
cargo fmt --all --check
cargo test --package countdown-core
cargo clippy --workspace --all-targets -- -D warnings   # on Linux add --target x86_64-pc-windows-gnu
cargo build --release --package countdown --features custom-protocol
cargo tauri build                                       # installer, needs tauri-cli
```

Set `COUNTDOWN_DRY_RUN=1` when running the app during development.

## Invariants

- If anything goes wrong, the PC stays on.
- The timer lives in Rust. The thread that ticks it never blocks.
- Time comes from interrupt time, which includes sleep; never from the wall clock.
- `SetThreadExecutionState` is only called from the keep-awake thread.
- The shutdown command lines are fixed; no input reaches them.
- No web server route can start, change or cancel a timer.
- `SC_CLOSE` minimizes during a countdown; `WM_CLOSE` on its own exits. Never prevent or hide on close.
- The window never uses `innerHTML`, and the CSP allows no inline script or style.
- Updates are Rust only; the page gets no updater permission. Without a real public key the plugin is not registered and nothing is requested.
- A timer and an update exclude each other through `Timer::begin_update`. Never install while a timer is active.
- Under HomeBase the app never installs or restarts itself. `--install-update` runs before any window, plugin, server or thread, takes the single-instance lock first and uses no network.
- An installer is verified against the built-in key, with its version, before it is started.
- `HOMEBASE_HUB_TOKEN` is removed from the environment first thing and never logged.
- The version is set only in `[workspace.package]` in `Cargo.toml`.
- The HomeBase id `countdown` and the installed path in `homebase.json` must not change.
