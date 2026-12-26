# PRD: Hibernate / Shutdown Timer (GUI app)

## 1. Overview

A Windows desktop app that hibernates or shuts down the PC after a countdown, keeping the PC awake until then. It replaces the console script `Hibernate_count.py` and its launcher `Hibernate_count.bat`.

**Goal:** a GUI with every feature the script has today.
**Platform:** Windows.

## 2. User flow

1. Open the app by double-clicking it.
2. Choose an action: **Hibernate** or **Shutdown**.
3. Choose a duration: a preset or a custom time.
4. Watch the countdown, and cancel at any point.
5. Get a warning 10 seconds before the end.
6. The PC hibernates or shuts down.

## 3. Functional requirements (parity with today)

### FR-1 Action selection
- Options: Hibernate (default), Shutdown.
- Fully usable by keyboard: Up/Down (wrapping around), Enter to select, Esc to cancel.

### FR-2 Duration selection
- The title names the chosen action, e.g. "Select time until Hibernate".
- Options in order: Custom (default), 15 minutes, 30 minutes, 45 minutes.
- Cancel is available.

### FR-3 Custom duration
- Accepts `ss`, `mm,ss` or `hh,mm,ss`.
- `,`, `:` and `/` all work as separators.
- Spaces around values are ignored, as are trailing `s` or `-` characters.
- Leading blank fields are dropped. Other blank fields count as 0.
- Only whole, non-negative numbers, at most 3 fields.
- Values above 59 are allowed (`90` = 90 seconds). There is no maximum.
- The total must be greater than zero.
- Invalid input shows an error with examples and lets the user retry.
- Empty input cancels.

| Input | Result |
|---|---|
| `30` or `30s` | 30 seconds |
| `30,10` | 30 min 10 s |
| `1:30:0` | 1 h 30 min |
| `33,` | 33 minutes |
| `1,,` | 1 hour |
| `,,33` | 33 seconds |
| `0`, `abc`, `1,2,3,4` | error |

### FR-4 Countdown
- Shows the action and the remaining time as `HH:MM:SS`, updated every second.
- Shows an activity indicator (today a text spinner).
- Color coding: Hibernate green, Shutdown red.
- Remaining time is calculated from a fixed end time, not by counting ticks.

### FR-5 Keep awake
- From countdown start, block system sleep and display-off, and request away mode.
- Restore normal sleep behavior on completion or cancel, before running the action.

### FR-6 Cancel
- The user can cancel at any time during setup or countdown (today Esc in menus, Ctrl+C elsewhere).
- Cancelling never runs the action, and confirms that the operation was cancelled.

### FR-7 10-second warning
- A Windows notification with a warning icon, shown once when 10 seconds or less remain (immediately for durations of 10 s or less).
- Title: "{Action} in 10 seconds".
- Message: "System will {action} in 10 seconds." followed by how to cancel.
- A failed notification must not stop the countdown.

### FR-8 Run the action
- At zero, show "Time's up", restore sleep behavior, wait about 1 second, then run:
  - Hibernate: `shutdown /h /f`
  - Shutdown: `shutdown /s /f`

### FR-9 Error handling
- If the command fails, show the command and its exit code.
- For a failed hibernate, also say: hibernation may be disabled, run `powercfg /hibernate on` as administrator.
- Keep the error visible until the user dismisses it.

## 4. Non-functional requirements
- Starts with a double-click, with no terminal window.
- Needs no third-party packages today (Python standard library and PowerShell only). A GUI toolkit may change this.
- No hard-coded install paths (the current `.bat` is tied to `E:\Desktop\Adm`).

## 5. Technical notes for the rebuild
- Keep awake uses `SetThreadExecutionState` with `ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_AWAYMODE_REQUIRED | ES_DISPLAY_REQUIRED`, and `ES_CONTINUOUS` alone to restore. The setting belongs to the calling thread, so set and clear it on the same long-lived thread. The script ignores failures; the app should check the return value.
- Do not block the UI thread with `sleep`; use the toolkit's timer.
- `msvcrt`, ANSI color setup and `os.system` are console-specific and can be replaced.

## 6. Current behavior to decide on
- **Force close:** `/f` closes apps without saving. Keep it, or make it an option?
- **Manual sleep or clock change:** if the end time has passed when the PC wakes, the action runs at once. Should it cancel instead?
- **Closing the window:** today it ends the timer. Should the app do the same, ask first, or minimize to the tray?

## 7. Suggested additions (not in the current script)
- Cancel button on the warning notification.
- Tray icon showing the remaining time.
- Pause, resume and add-time buttons.
- Remember the last action and duration.

## 8. Out of scope
- `test.py`, a bare seconds countdown with no system action.

## 9. Acceptance criteria
- Every row in the FR-3 table gives the stated result.
- Hibernate and Shutdown each run after a countdown.
- Cancel at any stage leaves the PC on and normal sleep restored.
- The warning appears once per countdown.
- With hibernation disabled, the FR-9 message appears.
