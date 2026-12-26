"use strict";

const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const RING = 2 * Math.PI * 124;
const WARNING_MS = 10000;
const WORDS = {
  hibernate: { title: "Hibernate", verb: "hibernate", cancel: "Cancel the hibernation?" },
  shutdown: { title: "Shutdown", verb: "shut down", cancel: "Cancel the shutdown?" },
};
const PHASE_SCREEN = {
  setup: "setup",
  running: "countdown",
  paused: "countdown",
  closing_apps: "closing",
  finishing: "message",
  executing: "message",
  missed: "message",
  failed: "message",
};

const $ = (id) => document.getElementById(id);
const boxes = [$("hh"), $("mm"), $("ss")];

let timer = null;
let revision = -1;
let action = "hibernate";
let seenPrompt = 0;
let dialogOpen = false;
let formError = "";
/* The update line, sent by Rust. */
let notice = null;

/* A command that arrives too late is refused, and the next update shows why. */
const send = (command, args) => invoke(command, args).catch(() => {});

const pad = (n) => String(n).padStart(2, "0");

function clockText(ms) {
  const total = Math.ceil(ms / 1000);
  return `${pad(Math.floor(total / 3600))}:${pad(Math.floor(total / 60) % 60)}:${pad(total % 60)}`;
}

function wallTime(timestamp) {
  const date = new Date(timestamp);
  return `${pad(date.getHours())}:${pad(date.getMinutes())}`;
}

const setText = (id, text) => {
  const node = $(id);
  if (node.textContent !== text) node.textContent = text;
};

/* Setup form */

const boxValues = () => boxes.map((box) => Number(box.value));

function totalSeconds() {
  const [h, m, s] = boxValues();
  return h * 3600 + m * 60 + s;
}

function fillBoxes(hours, minutes, seconds) {
  [hours, minutes, seconds].forEach((value, i) => (boxes[i].value = pad(value)));
}

function setSlider(minutes) {
  const slider = $("preset");
  slider.value = String(Math.min(60, Math.round(minutes / 5) * 5));
  slider.style.setProperty("--filled", `${(Number(slider.value) / 60) * 100}%`);
}

function formChanged() {
  formError = "";
  renderForm();
}

function renderForm() {
  document.body.classList.toggle("shutdown", (timer && timer.phase !== "setup" ? timer.action : action) === "shutdown");
  $("pick-hibernate").setAttribute("aria-pressed", String(action === "hibernate"));
  $("pick-shutdown").setAttribute("aria-pressed", String(action === "shutdown"));
  $("force-row").hidden = action !== "shutdown";
  const updating = Boolean(timer && timer.updating);
  $("start").disabled = totalSeconds() === 0 || updating;
  setText("update-text", notice ? notice.text : "");
  $("update-button").hidden = !notice || !notice.button || updating;
  setSlider(totalSeconds() / 60);

  const note = $("setup-note");
  const text = formError || (timer && timer.cancelled ? "Timer cancelled. The PC stays on." : "");
  note.hidden = !text;
  note.classList.toggle("error", Boolean(formError));
  setText("setup-note", text);
}

function pick(next) {
  action = next;
  formChanged();
}

function fromSlider(minutes) {
  fillBoxes(Math.floor(minutes / 60), minutes % 60, 0);
  formChanged();
}

function focusBox(index) {
  if (boxes[index]) boxes[index].focus();
}

async function paste(event) {
  event.preventDefault();
  const text = event.clipboardData.getData("text");
  if (!text.trim()) return;
  try {
    const time = await invoke("parse_time", { text });
    fillBoxes(time.hours, time.minutes, time.seconds);
    formChanged();
  } catch (error) {
    formError = String(error);
    renderForm();
  }
}

boxes.forEach((box, index) => {
  box.addEventListener("focus", () => box.select());
  /* Keeps the selection made on focus when the box is clicked. */
  box.addEventListener("mouseup", (event) => event.preventDefault());
  box.addEventListener("input", () => {
    box.value = box.value.replace(/\D/g, "").slice(0, 2);
    if (box.value.length === 2) focusBox(index + 1);
    formChanged();
  });
  box.addEventListener("blur", () => (box.value = pad(Number(box.value))));
  box.addEventListener("keydown", (event) => {
    if ([",", ":", "/"].includes(event.key)) {
      event.preventDefault();
      focusBox(index + 1);
    } else if (event.key === "Backspace" && box.value === "") {
      event.preventDefault();
      focusBox(index - 1);
    }
  });
  box.addEventListener("paste", paste);
});

async function start() {
  if (totalSeconds() === 0 || timer.updating) return;
  const [hours, minutes, seconds] = boxValues();
  try {
    await invoke("start", { action, hours, minutes, seconds, force: $("force").checked });
    document.activeElement.blur();
  } catch (error) {
    formError = String(error);
    renderForm();
  }
}

/* Screens */

function renderCountdown() {
  const paused = timer.phase === "paused";
  const words = WORDS[timer.action];
  $("countdown").classList.toggle("paused", paused);
  setText("head", paused ? "Paused" : `${words.title} in`);
  setText("time", clockText(timer.remaining_ms));
  setText("at", paused ? words.title : `at ${wallTime(Date.now() + timer.remaining_ms)}`);
  const share = timer.total_ms ? timer.remaining_ms / timer.total_ms : 0;
  $("arc").style.strokeDasharray = `${share * RING} ${RING}`;
  $("pill").setAttribute("aria-pressed", String(!paused));
  setText("pill-text", paused ? "Keep awake is off" : "The PC stays awake until then");
  setText("pause", paused ? "Resume" : "Pause");
}

function appRow(app) {
  const row = document.createElement("li");
  const cell = document.createElement("span");
  cell.className = "name";
  cell.title = app.name;
  const name = document.createElement("span");
  name.textContent = app.name;
  cell.append(name);
  const status = document.createElement("span");
  row.append(cell, status);
  return row;
}

function renderClosing() {
  $("closing-bar").style.width = `${(timer.closing_remaining_ms / timer.closing_total_ms) * 100}%`;
  const list = $("apps");
  const same = list.children.length === timer.apps.length
    && timer.apps.every((app, i) => list.children[i].firstChild.title === app.name);
  if (!same) {
    list.replaceChildren(...timer.apps.map(appRow));
    /* Names that do not fit slide from side to side. */
    for (const { firstChild: cell } of list.children) {
      const over = cell.firstChild.offsetWidth - cell.clientWidth;
      if (over > 0) {
        cell.style.setProperty("--shift", `-${over}px`);
        cell.firstChild.classList.add("slide");
      }
    }
  }
  timer.apps.forEach((app, i) => {
    const status = list.children[i].lastChild;
    status.className = app.open ? "status open" : "status";
    status.textContent = app.open ? "Still open" : "Closed";
  });
}

function messageContent() {
  const words = WORDS[timer.action];
  switch (timer.phase) {
    case "finishing":
      return { title: "Time's up", text: `The PC is about to ${words.verb}.`, cancel: true };
    case "executing":
      return timer.action === "hibernate"
        ? { title: "Time's up", text: "Hibernating now." }
        : {
          title: "Shutting down",
          text: timer.force
            ? "Windows is shutting down."
            : "Windows is shutting down. An app with unsaved work can hold this up.",
          dismiss: timer.can_dismiss && "Back to setup",
        };
    case "missed":
      return {
        title: "Timer missed",
        text: `The PC was asleep at ${wallTime(Date.now() - timer.since_due_ms)}, when it was due to `
          + `${words.verb}. The timer was cancelled and the PC stays on.`,
        close: true,
        dismiss: "Set a new timer",
      };
    default:
      return {
        title: `Could not ${words.verb}`,
        text: timer.failure.detail,
        command: timer.failure.command,
        hint: timer.failure.hint,
        close: true,
        dismiss: "Dismiss",
      };
  }
}

function renderMessage() {
  const content = messageContent();
  setText("message-title", content.title);
  setText("message-text", content.text);
  for (const part of ["command", "hint"]) {
    $(`message-${part}`).hidden = !content[part];
    setText(`message-${part}`, content[part] || "");
  }
  $("message-close").hidden = !content.close;
  $("message-cancel").hidden = !content.cancel;
  $("message-dismiss").hidden = !content.dismiss;
  setText("message-dismiss", content.dismiss || "");
  $("message-buttons").hidden = !(content.close || content.cancel || content.dismiss);
}

/* The cancel window over the countdown */

function setDialog(open) {
  if (dialogOpen === open) return;
  dialogOpen = open;
  $("scrim").hidden = !open;
  $("screens").inert = open;
  if (open) $("dialog-cancel").focus();
}

function renderDialog() {
  if (timer.prompt > seenPrompt && timer.phase === "running") setDialog(true);
  seenPrompt = timer.prompt;
  if (timer.phase !== "running") setDialog(false);
  if (!dialogOpen) return;
  setText("dialog-title", WORDS[timer.action].cancel);
  $("dialog-bar").style.width = `${Math.min(1, timer.remaining_ms / WARNING_MS) * 100}%`;
}

function render() {
  const screen = PHASE_SCREEN[timer.phase];
  for (const node of $("screens").children) node.hidden = node.id !== screen;
  $("dry-run").hidden = !timer.dry_run;
  $("notice").hidden = !(timer.keep_awake_failed && ["running", "closing_apps", "finishing"].includes(timer.phase));
  renderForm();
  if (screen === "countdown") renderCountdown();
  if (screen === "closing") renderClosing();
  if (screen === "message") renderMessage();
  renderDialog();
}

function update(next, nextRevision) {
  if (nextRevision < revision) return;
  revision = nextRevision;
  timer = next;
  render();
}

/* Buttons and keys */

const togglePause = () => send(timer.phase === "paused" ? "resume" : "pause");

const clicks = {
  "pick-hibernate": () => pick("hibernate"),
  "pick-shutdown": () => pick("shutdown"),
  start,
  "update-button": () => send("start_update"),
  quit: () => send("quit"),
  add5: () => send("add_time", { minutes: 5 }),
  add15: () => send("add_time", { minutes: 15 }),
  pause: togglePause,
  pill: togglePause,
  cancel: () => send("cancel"),
  "cancel-shutdown": () => send("cancel"),
  "message-cancel": () => send("cancel"),
  "message-close": () => send("quit"),
  "message-dismiss": () => send("dismiss"),
  "dialog-pause": () => {
    setDialog(false);
    send("pause");
  },
  "dialog-cancel": () => send("cancel"),
};
for (const [id, handler] of Object.entries(clicks)) $(id).addEventListener("click", handler);

$("preset").addEventListener("input", (event) => fromSlider(Number(event.target.value)));

function escape() {
  if (dialogOpen) return setDialog(false);
  switch (timer.phase) {
    case "setup":
      return send("quit");
    case "running":
    case "paused":
    case "closing_apps":
    case "finishing":
      return send("cancel");
    case "missed":
    case "failed":
      return send("dismiss");
    default:
      return undefined;
  }
}

function setupKeys(event) {
  if (event.key === "Enter" && !["quit", "update-button"].includes(event.target.id)) {
    event.preventDefault();
    start();
  } else if ((event.key === "ArrowUp" || event.key === "ArrowDown") && event.target.id !== "preset") {
    event.preventDefault();
    if (boxes.includes(event.target)) {
      const step = event.key === "ArrowUp" ? 5 : -5;
      const slider = $("preset");
      fromSlider(Math.max(0, Math.min(60, Number(slider.value) + step)));
      event.target.select();
    } else {
      pick(action === "hibernate" ? "shutdown" : "hibernate");
      if (event.target.classList.contains("choice")) $(`pick-${action}`).focus();
    }
  }
}

document.addEventListener("keydown", (event) => {
  if (!timer) return;
  /* A held key must not start, cancel or press anything a second time. */
  if (event.repeat && (event.key === "Enter" || event.key === "Escape")) {
    event.preventDefault();
    return;
  }
  if (event.key === "Escape") {
    event.preventDefault();
    escape();
  } else if (dialogOpen && event.key === "Tab") {
    event.preventDefault();
    const onCancel = document.activeElement === $("dialog-cancel");
    $(onCancel ? "dialog-pause" : "dialog-cancel").focus();
  } else if (!dialogOpen && timer.phase === "setup") {
    setupKeys(event);
  }
});

document.addEventListener("contextmenu", (event) => event.preventDefault());

async function main() {
  await listen("state", ({ payload }) => update(payload.timer, payload.revision));
  await listen("update", ({ payload }) => {
    notice = payload;
    if (timer) renderForm();
  });
  const state = await invoke("get_state");
  const { settings } = state;
  action = settings.action;
  $("force").checked = settings.force;
  fillBoxes(settings.hours, settings.minutes, settings.seconds);
  seenPrompt = state.timer.prompt;
  /* An update line that already arrived is the newer one. */
  notice = notice || state.update;
  if (timer) render();
  update(state.timer, state.revision);
}

main();
