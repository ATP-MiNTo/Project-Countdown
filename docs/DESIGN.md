# Shutdown timer: design proposal

Dec 26, 2026

## Summary

The app is one small Windows program, built with Tauri. It opens on its own or from HomeBase, counts down, then hibernates or shuts down the PC.

- **Closing the window never stops or pauses the countdown.** The window minimizes and the timer keeps going. Ten seconds before the end, a notification lets you cancel.
- **Shutdown asks open apps to quit first.** They get up to 30 seconds. Apps still open after that are force-closed, unless that option is off.
- **Only the app’s own window can start or cancel a timer.** Web pages and other programs cannot do it through the local web server.
- **Rust is needed only to build the app.** HomeBase can start the installed version, which needs no Rust.
- **If something goes wrong, the PC stays on.** A missed timer or a stop from HomeBase cancels the countdown.

The proposed HomeBase id is `countdown` and the name is Project Countdown. HomeBase does not allow the id to change later.

## Setting the time

A **Preset** slider and three boxes for hours, minutes and seconds always show the same time.

- **Slider:** 0 to 60 minutes in steps of 5, with marks at 15, 30, 45 and 60. Moving it fills the boxes.
- **Boxes:** click any box and type. After two digits the cursor moves to the next box. Typing `,`, `:` or `/` moves on early, and Backspace in an empty box goes back.
- **Pasting** a time such as `1:30:0` fills all three boxes, using the PRD’s rules for custom times.
- **Limits:** Start is off while the time is zero. Values above 59 still work, so `90` in seconds means 90 seconds. Two digits per box makes 99:99:99 the longest time, where the PRD has no maximum.

## Closing the window

The countdown keeps its fixed end time whatever happens to the window. No prompt ever holds it up.

| What happens | What the app does |
| --- | --- |
| You click X or press Alt+F4 during a countdown | Minimizes the window and keeps counting, without a notification |
| You click the 10-second notification | Opens the cancel window: a countdown bar, **Cancel timer** and **Pause** |
| You do nothing in the cancel window | The countdown finishes and the action runs |
| You click X with no timer running | Closes the app |
| HomeBase stops the app, or HomeBase itself quits | Cancels the timer, restores normal sleep and exits at once |

The window minimizes to the taskbar instead of hiding in the tray, because HomeBase does not allow hiding. The behaviour is the same with and without HomeBase.

Windows sends a different first message for a click on X (`SC_CLOSE`) than HomeBase sends for a stop (`WM_CLOSE`). The app uses that to tell them apart. This is the first thing to test on a real PC. If it proves unreliable, the app draws its own title bar and X button.

## Warning at 10 seconds

A notification appears once, with a **Cancel timer** button. Clicking elsewhere on it opens the cancel window. Pressing Esc there closes it and the countdown carries on. The taskbar button also flashes, in case notifications are turned off. If you add time after the warning, it appears again before the new end time.

## When the timer ends

| Step | What happens |
| --- | --- |
| The end time is reached | If the PC was asleep at that time, the timer is cancelled, the PC stays on and the app says it was missed |
| Hibernate | "Time's up" for about a second, then hibernate. Apps stay open |
| Shutdown | Every open app is asked to quit. The app waits until they close, 30 seconds at most, and Cancel still works |
| Force close on (default) | Shut down at once and force-close whatever is left |
| Force close off | Shut down without force. If an app refuses, Windows names it and waits for you |

- **The 30 seconds replace Windows’ own 30-second delay.** They do not add to it. If every app closes sooner, the PC shuts down sooner.
- **Unsaved work:** an app such as Word can show its save prompt during those 30 seconds. With force close on, work still unsaved after that is lost.
- **Cancel during the 30 seconds** keeps the PC on, but apps that already quit stay closed.
- **HomeBase is not asked to quit.** Closing it would stop this app and cancel the shutdown.
- **Apps running as administrator** cannot be asked by a normal program. Windows closes them in the final step.
- **Hibernate** runs `shutdown /h /f`, the same command as today, about one second after “Time’s up”.

The final shutdown command is `shutdown /s /f /t 0` with force close on and `shutdown /s /t 0` with it off. The `/t 0` matters: Microsoft documents that [any delay above 0 turns force close on](https://learn.microsoft.com/en-us/windows-server/administration/windows-commands/shutdown), and that leaving `/t` out means 30 seconds.

## Sleep and clock changes

The app keeps the PC and screen awake during a countdown and through the 30 seconds. It cannot stop you from putting the PC to sleep yourself.

- If the PC wakes before the end time, the countdown carries on to the same end time.
- If it wakes after the end time, the timer is cancelled and the app says it was missed.
- Changing the Windows clock has no effect, because the app measures elapsed time instead.
- A paused timer lets the PC sleep as normal.

## How it is built

One program does everything. The timer lives in the Rust part, so a slow or closed page can never delay or lose it.

| Part | Job |
| --- | --- |
| Timer (Rust) | Holds the end time, pause, warning, missed check and the steps after the timer ends |
| Windows layer (Rust) | Keep awake, asking apps to quit, the shutdown command, telling X from a stop |
| Notifications and tray (Rust) | Clickable notifications with a cancel button, tray icon |
| Window (HTML, CSS, JavaScript) | Shows the screens and sends clicks to the timer. No framework, so building needs no Node |
| Local web server (Rust) | Runs only when HomeBase starts the app. Answers the health check |

Tauri’s own notification plugin [supports buttons only on mobile](https://v2.tauri.app/plugin/notification), so the app uses the [Windows notification library](https://docs.rs/crate/tauri-winrt-notification/0.7.1/source/src/lib.rs) directly.

Keep awake includes away mode, as today. On PCs that support it, pressing Sleep then only makes the PC look asleep and the countdown carries on.

## Security

The local web server has no address that starts, changes or cancels a timer. Another web page or program that finds the port can only read a page saying the timer runs in its own window.

- The window loads its pages from inside the program, and only that window can send commands to the timer.
- The server listens on `127.0.0.1` only and refuses requests with the wrong Host header.
- HomeBase’s **Open** button brings the app window to the front. That request must carry HomeBase’s signature.
- The shutdown commands are fixed text. Nothing typed by a user becomes part of a command.

This differs from the [HomeBase protocol](https://raw.githubusercontent.com/ATP-MiNTo/Homebase/HEAD/docs/app-protocol.md) in one place. It says the window should load its page from the local web server. Loading it from inside the program is safer here, and HomeBase only checks that the server answers.

## Running from HomeBase

HomeBase starts the installed app when it finds one, and otherwise builds it from source.

|  | Installed app (recommended) | From source |
| --- | --- | --- |
| Started by | The `desktop` path in `homebase.json` | `scripts\start.cmd` |
| Needs | Nothing extra | Rust and Microsoft C++ Build Tools |
| First start | Immediate | Slow, because it compiles the app |
| Browser tab | None | HomeBase opens one, which points to the app window |

- `start.cmd` checks for Rust and the C++ tools itself. If one is missing, it stops and says what to install.
- It rebuilds only when the source has changed.
- The protocol also requires a macOS and Linux command. That script prints “Windows only” and stops with an error.
- If the app is already open, a second start brings the first window forward and exits, as the protocol asks.
- A timer started from HomeBase ends if HomeBase quits. For a long countdown, start the app from its own shortcut.

Nothing here depends on the request to HomeBase for Rust checks and a separate stop signal.

## Extras in version 1

- **Pause and resume:** the Pause button and the “stays awake” pill do the same thing. Pausing stops the clock, turns keep awake off and changes the pill’s dot from green to red. Resuming turns both back on and moves the end time later by the length of the pause.
- **Add time:** +5 and +15 minute buttons.
- **Tray icon:** shows the minutes left while a timer runs, with a menu to open, pause, add 5 minutes or cancel.
- **Remember last choice:** the action, duration and force close setting are preselected next time. The first run starts on Hibernate and 15 minutes, with force close on.
- **Cancel button** on the 10-second notification.

Everything else in the PRD stays as written, including full keyboard use and the error message for a failed hibernate. Choosing the action and the duration share one screen. Up and Down switch the action or move the slider, Enter starts and Esc cancels.

## Updates and releases

A tag `vX.Y.Z` that matches the version in `Cargo.toml` builds the installer and creates a GitHub release. With the signing key set up, the release also holds the signature and `latest.json`.

The installed app reads `latest.json` once, a moment after it starts. A newer version shows as one line with an **Update** button on the setup screen. A failed check shows nothing. Updating and timing exclude each other.

| Run by | What **Update** does |
| --- | --- |
| You | Downloads, verifies and runs the installer, which restarts the app |
| HomeBase, with `"update": "homebase"` approved | Downloads, verifies and saves the installer, then asks HomeBase. HomeBase stops the app, runs it with `--install-update` and starts it again |
| HomeBase without that approval | No button. The line says the version is on GitHub |

The installer is signed with the owner's own key, and the signature includes the version, so an older installer cannot be passed off as newer. A build without the public key never looks for updates. See "Update key" in the README.

## To test on a real PC

These points come from documentation or experience and are not yet proven. Each is tested before the parts that rely on it are built.

| Test | If it fails |
| --- | --- |
| X, Alt+F4 and the taskbar’s close are told apart from a HomeBase stop | Draw our own title bar and X button |
| Clicking the 10-second notification opens the cancel window with time left to use it | Bring the app window to the front at 10 seconds instead |
| Chrome, Edge and Firefox reopen all their windows after being asked to quit | Leave browsers for Windows to close in the final step |
| Apps that only hide in the tray when closed do not use up the 30 seconds | Count a hidden window as closed |

Automated tests cover the custom time table, the timer (pause, add time, sleep, one warning) and the steps after zero. They use a fake clock and a fake shutdown command, so no test can turn off a PC.

## Build order

1. Project setup, `homebase.json` and start scripts, plus the four tests above
2. Timer and custom time parser
3. Window screens
4. Keep awake, notifications, tray and closing behaviour
5. Asking apps to quit, shutdown and hibernate, error messages
6. Installer, then a full check against the PRD’s acceptance criteria on your PC
