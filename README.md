# Project Countdown

A Windows app that hibernates or shuts down the PC after a countdown, and keeps it awake until then.

- Pick the time with the slider, type it, or paste it (`30`, `30,10`, `1:30:0`).
- Closing the window during a countdown only minimizes it. A notification warns you 10 seconds before the end.
- Before a shutdown, open apps are asked to quit and get up to 30 seconds. You choose whether the rest are force-closed.
- If the PC sleeps past the end time, the timer is cancelled and the PC stays on.

## Install

Download `Project-Countdown_..._x64-setup.exe` from the latest [release](https://github.com/ATP-MiNTo/Project-Countdown/releases/latest) and run it. It installs for the current user only and needs no administrator. It has no Windows code signature, so Windows may ask you to confirm.

The installed app checks for a newer release once when it starts. If there is one, the setup screen offers **Update**. Nothing is installed while a timer runs.

## Run from source

Needs Rust 1.92 or newer and the Microsoft C++ Build Tools ("Desktop development with C++").

```bat
scripts\start.cmd
```

To try it without hibernating, shutting down or closing anything:

```bat
set COUNTDOWN_DRY_RUN=1
scripts\start.cmd
```

## HomeBase

`homebase.json` registers the app as `countdown`. HomeBase starts the installed app when it finds one and otherwise builds from source. A timer started from HomeBase ends if HomeBase stops the app or quits, so for a long countdown start it from its own shortcut.

When you approve `"update": "homebase"`, **Update** works under HomeBase too: the app saves the verified installer, HomeBase stops it, runs it once to install and starts it again. This needs HomeBase 0.15.0 or later.

## Release

1. Set the new version in `Cargo.toml` under `[workspace.package]`. It is the only place.
2. Run `cargo check` to update `Cargo.lock`, and commit both.
3. Tag and push: `git tag vX.Y.Z` then `git push origin vX.Y.Z`.

The Release workflow checks the tag against the version, tests, builds the installer and creates the GitHub release.

## Update key

Updates are signed with a key of your own. Until it is set up, releases hold only the installer and the app does not look for updates.

1. Install the CLI: `cargo install tauri-cli --version 2.13.1 --locked`.
2. Make the key, outside the repository, and give it a password: `cargo tauri signer generate -w %USERPROFILE%\.tauri\countdown.key`
3. Put the contents of `countdown.key.pub` in `src-tauri/tauri.updater.conf.json` as `pubkey`, in place of `REPLACE_WITH_UPDATER_PUBLIC_KEY`, and commit it.
4. In the repository on GitHub, under Settings > Secrets and variables > Actions, add `TAURI_SIGNING_PRIVATE_KEY` (the contents of `countdown.key`) and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`.
5. Back up the key and its password somewhere safe. Never commit the key. If you lose it, installed copies can no longer update.

A copy installed from a release made before the key cannot update itself. Install the first signed release by hand.
