import wasmUrl from "./pkg/replicant_wasm_bg.wasm?url";
import {
  decodeState,
  encodeState,
  formatCount,
  formatSize,
  parseCount,
  parseSize,
  quote,
  type State,
} from "./format";
import type {
  Addition,
  Dfa,
  Job,
  Limits,
  Mode,
  Outcome,
  PatternReport,
  PatternsReport,
  WorkerMessage,
} from "./protocol";

const $ = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;

const inputs = {
  left: $<HTMLInputElement>("left"),
  right: $<HTMLInputElement>("right"),
  test: $<HTMLInputElement>("test"),
  dfa: $<HTMLSelectElement>("dfa"),
  nfa_limit: $<HTMLInputElement>("nfa_limit"),
  dfa_limit: $<HTMLInputElement>("dfa_limit"),
  determinize_limit: $<HTMLInputElement>("determinize_limit"),
  state_limit: $<HTMLInputElement>("state_limit"),
};
const modeInputs = [...document.querySelectorAll<HTMLInputElement>('input[name="mode"]')];
const resultEl = $("result");
const progressEl = $("progress");
const elapsedEl = $("elapsed");
const limitErrorEl = $("limit-error");
const statusEls = { left: $("left-status"), right: $("right-status") };

const LIMIT_KEYS = ["nfa_limit", "dfa_limit", "determinize_limit", "state_limit"] as const;

let defaults: State;
let state: State;

// ---- The worker ----------------------------------------------------------

// Compile the module once; every replacement worker reuses it.
const module = WebAssembly.compileStreaming(fetch(wasmUrl)).catch(async () =>
  WebAssembly.compile(await (await fetch(wasmUrl)).arrayBuffer()),
);

let worker: Worker;
let nextId = 0;
/** The job the worker is running, if any. */
let running: { job: Job; start: number } | null = null;
/** A job waiting for `running` to finish, because it only changes the test string. */
let pending: Job | null = null;
let progressTimer = 0;

function startWorker() {
  worker = new Worker(new URL("./worker.ts", import.meta.url), { type: "module" });
  worker.onmessage = (event: MessageEvent<WorkerMessage>) => onMessage(event.data);
  module.then((compiled) => worker.postMessage({ module: compiled }));
}

function restartWorker() {
  worker.terminate();
  running = null;
  pending = null;
  stopProgress();
  startWorker();
}

function onMessage(message: WorkerMessage) {
  if (message.type === "ready") {
    if (!defaults) initialize(message.defaults);
    return;
  }
  if (message.id !== running?.job.id) return;
  if (message.type === "patterns") {
    renderPatterns(message.report);
    return;
  }
  const ms = message.type === "outcome" ? message.ms : 0;
  stopProgress();
  running = null;
  if (message.type === "outcome") {
    renderOutcome(message.outcome, ms);
  } else {
    renderMessage("error", "Something went wrong", message.message);
    restartWorker();
  }
  if (pending) {
    const job = pending;
    pending = null;
    send(job);
  }
}

function send(job: Job) {
  running = { job, start: performance.now() };
  worker.postMessage(job);
  resultEl.classList.add("stale");
  startProgress();
}

function startProgress() {
  clearInterval(progressTimer);
  progressTimer = window.setInterval(() => {
    if (!running) return;
    const seconds = (performance.now() - running.start) / 1000;
    // Only show progress for comparisons that are noticeably slow.
    if (seconds < 0.3) return;
    progressEl.hidden = false;
    elapsedEl.textContent = `Comparing… ${seconds.toFixed(1)} s`;
  }, 100);
}

function stopProgress() {
  clearInterval(progressTimer);
  progressEl.hidden = true;
  resultEl.classList.remove("stale");
}

// ---- State ---------------------------------------------------------------

function initialize(limits: Limits) {
  defaults = {
    left: "a(b|c)",
    right: "a(b|c)*",
    mode: "compare",
    test: "",
    dfa: "auto",
    limits: {
      nfa_limit: formatSize(limits.nfa_limit),
      dfa_limit: formatSize(limits.dfa_limit),
      determinize_limit: formatSize(limits.determinize_limit),
      state_limit: formatCount(limits.state_limit),
    },
  };
  for (const key of LIMIT_KEYS) inputs[key].placeholder = defaults.limits[key];
  loadState();
  window.addEventListener("hashchange", loadState);
}

function loadState() {
  state = decodeState(location.hash.slice(1), defaults);
  inputs.left.value = state.left;
  inputs.right.value = state.right;
  inputs.test.value = state.test;
  inputs.dfa.value = state.dfa;
  for (const key of LIMIT_KEYS) inputs[key].value = state.limits[key];
  for (const input of modeInputs) input.checked = input.value === state.mode;
  schedule(0);
}

function readState(): State {
  const limits = { ...state.limits };
  for (const key of LIMIT_KEYS) limits[key] = inputs[key].value;
  return {
    left: inputs.left.value,
    right: inputs.right.value,
    test: inputs.test.value,
    mode: (modeInputs.find((input) => input.checked)?.value ?? "compare") as Mode,
    dfa: inputs.dfa.value as Dfa,
    limits,
  };
}

let debounce = 0;

function onInput() {
  state = readState();
  const fragment = encodeState(state, defaults);
  history.replaceState(null, "", `#${fragment}`);
  schedule(150);
}

function schedule(delay: number) {
  clearTimeout(debounce);
  debounce = window.setTimeout(run, delay);
}

function run() {
  const limits = parseLimits();
  if (limits instanceof Error) {
    limitErrorEl.textContent = limits.message;
    limitErrorEl.hidden = false;
    return;
  }
  limitErrorEl.hidden = true;
  const job: Job = {
    id: nextId++,
    compile: {
      left: state.left,
      right: state.right,
      dfa: state.dfa,
      nfa_limit: limits.nfa_limit,
      dfa_limit: limits.dfa_limit,
      determinize_limit: limits.determinize_limit,
    },
    compare: { mode: state.mode, state_limit: limits.state_limit },
    test: state.test === "" ? null : state.test,
  };
  if (!running) {
    send(job);
  } else if (sameExceptTest(job, running.job)) {
    // Keep the slow comparison; the test result follows when it finishes.
    pending = job;
  } else {
    restartWorker();
    send(job);
  }
}

function sameExceptTest(a: Job, b: Job) {
  return (
    JSON.stringify([a.compile, a.compare]) === JSON.stringify([b.compile, b.compare])
  );
}

function parseLimits(): Limits | Error {
  const limits = {} as Limits;
  const labels = {
    nfa_limit: "NFA size",
    dfa_limit: "DFA size",
    determinize_limit: "Determinization",
    state_limit: "State pairs",
  };
  for (const key of LIMIT_KEYS) {
    const raw = state.limits[key];
    const value = key === "state_limit" ? parseCount(raw) : parseSize(raw);
    inputs[key].toggleAttribute("aria-invalid", value instanceof Error);
    if (value instanceof Error) return new Error(`${labels[key]}: ${value.message}`);
    limits[key] = value;
  }
  return limits;
}

// ---- Rendering -----------------------------------------------------------

function renderPatterns(report: PatternsReport) {
  for (const side of ["left", "right"] as const) {
    renderPattern(statusEls[side], inputs[side], report[side]);
  }
}

function renderPattern(el: HTMLElement, input: HTMLInputElement, report: PatternReport) {
  el.replaceChildren();
  input.toggleAttribute("aria-invalid", report.error !== null);
  if (report.error !== null) {
    el.append(element("pre", "error", report.error));
    return;
  }
  if (report.test_match !== null) {
    el.append(
      element(
        "span",
        report.test_match ? "match" : "no-match",
        report.test_match ? "Matches the test string" : "Does not match the test string",
      ),
    );
  }
  if (report.lazy) {
    el.append(element("span", "note", "Compiled to a lazy DFA: its full DFA exceeded a limit"));
  }
}

function renderOutcome(outcome: Outcome | null, ms: number) {
  if (outcome === null) {
    renderMessage("muted", "Fix the pattern errors above to compare.");
    return;
  }
  const time = element("p", "time", ms < 1 ? "Took under 1 ms" : `Took ${formatMs(ms)}`);
  switch (outcome.mode) {
    case "compare":
      if (outcome.equivalent) {
        resultEl.replaceChildren(
          verdict("yes", "Equivalent"),
          paragraph("Both patterns match exactly the same strings."),
          time,
        );
      } else {
        resultEl.replaceChildren(
          verdict("no", "Different"),
          paragraph(
            "Shortest counterexample ",
            example(outcome.counterexample!),
            `, matched only by the ${outcome.matches} pattern.`,
          ),
          time,
        );
      }
      break;
    case "relation":
      const [title, explanation] = CONTAINMENT[outcome.containment];
      resultEl.replaceChildren(
        verdict(outcome.containment === "equal" ? "yes" : "neutral", title),
        paragraph(
          explanation,
          outcome.disjoint
            ? " No string matches both."
            : " Some strings match both.",
        ),
        regions([
          ["Left only", outcome.left_minus_right],
          ["Right only", outcome.right_minus_left],
          ["Both", outcome.intersection],
        ]),
        time,
      );
      break;
    case "subset":
      if (outcome.holds) {
        resultEl.replaceChildren(
          verdict("yes", "Subset"),
          paragraph("Every string the left pattern matches, the right pattern matches too."),
          addition(outcome.addition!),
          time,
        );
      } else {
        resultEl.replaceChildren(
          verdict("no", "Not a subset"),
          paragraph(
            "The left pattern matches ",
            example(outcome.counterexample!),
            ", but the right pattern does not.",
          ),
          time,
        );
      }
      break;
    case "disjoint":
      if (outcome.holds) {
        resultEl.replaceChildren(
          verdict("yes", "Disjoint"),
          paragraph("No string matches both patterns."),
          time,
        );
      } else {
        resultEl.replaceChildren(
          verdict("no", "Not disjoint"),
          paragraph("Both patterns match ", example(outcome.counterexample!), "."),
          time,
        );
      }
      break;
    case "error":
      resultEl.replaceChildren(
        verdict("error", "Couldn't decide within the limits"),
        element("pre", "error", outcome.message),
        paragraph("Raise or remove a limit under “Limits and engine” to try again."),
      );
      break;
  }
}

const CONTAINMENT = {
  equal: ["Equal", "The patterns match the same strings."],
  subset: ["Subset", "The right pattern matches everything the left does, and more."],
  superset: ["Superset", "The left pattern matches everything the right does, and more."],
  incomparable: ["Incomparable", "Each pattern matches strings the other doesn't."],
} as const;

function addition(value: Addition): HTMLElement {
  switch (value.status) {
    case "found":
      return paragraph(
        "The right pattern also matches ",
        example(value.input),
        ", which the left does not.",
      );
    case "none":
      return paragraph("The patterns are equal: the right pattern adds nothing.");
    case "unknown":
      return paragraph(`What the right pattern adds is unknown: ${value.reason}.`);
  }
}

function regions(rows: [string, string | null][]): HTMLElement {
  const table = document.createElement("table");
  table.className = "regions";
  for (const [label, value] of rows) {
    const row = table.insertRow();
    row.append(element("th", "", label));
    const cell = row.insertCell();
    cell.append(value === null ? element("span", "muted", "none") : example(value));
  }
  return table;
}

function renderMessage(kind: string, title: string, detail?: string) {
  resultEl.replaceChildren(element("p", kind, title));
  if (detail) resultEl.append(element("pre", "error", detail));
}

function verdict(kind: string, text: string) {
  return element("h2", `verdict ${kind}`, text);
}

function example(input: string): Node {
  const code = element("code", "example", quote(input));
  if (input !== "") return code;
  const span = document.createElement("span");
  span.append(code, element("span", "muted", " (the empty string)"));
  return span;
}

function paragraph(...parts: (string | Node)[]) {
  const p = document.createElement("p");
  p.append(...parts);
  return p;
}

function element(tag: string, className: string, text?: string) {
  const el = document.createElement(tag);
  if (className) el.className = className;
  if (text !== undefined) el.textContent = text;
  return el;
}

function formatMs(ms: number) {
  return ms < 1000 ? `${Math.round(ms)} ms` : `${(ms / 1000).toFixed(2)} s`;
}

// ---- Events --------------------------------------------------------------

for (const input of [inputs.left, inputs.right, inputs.test, ...LIMIT_KEYS.map((k) => inputs[k])]) {
  input.addEventListener("input", onInput);
}
inputs.dfa.addEventListener("change", onInput);
for (const input of modeInputs) input.addEventListener("change", onInput);

$("stop").addEventListener("click", () => {
  restartWorker();
  renderMessage("muted", "Stopped.");
});

$("reset").addEventListener("click", () => {
  inputs.dfa.value = defaults.dfa;
  for (const key of LIMIT_KEYS) inputs[key].value = defaults.limits[key];
  onInput();
});

// ---- Theme ---------------------------------------------------------------

// `index.html` applies the saved theme before the first paint. The menu
// follows the WAI-ARIA menu button pattern: arrow keys move between options,
// Escape closes it, and focus returns to the button.

type Theme = "auto" | "light" | "dark";
const THEME_NAMES: Record<Theme, string> = { auto: "System", light: "Light", dark: "Dark" };

const themeButton = $<HTMLButtonElement>("theme-button");
const themeMenu = $("theme-menu");
const themeItems = [...themeMenu.querySelectorAll<HTMLButtonElement>("[data-theme-value]")];

function showTheme(theme: Theme) {
  for (const item of themeItems) {
    item.setAttribute("aria-checked", String(item.dataset.themeValue === theme));
  }
  const icon = themeItems.find((item) => item.dataset.themeValue === theme)!.querySelector(".icon")!;
  themeButton.replaceChildren(icon.cloneNode(true));
  const label = `Theme: ${THEME_NAMES[theme]}`;
  themeButton.setAttribute("aria-label", label);
  themeButton.title = label;
}

function setTheme(theme: Theme) {
  if (theme === "auto") delete document.documentElement.dataset.theme;
  else document.documentElement.dataset.theme = theme;
  try {
    if (theme === "auto") localStorage.removeItem("theme");
    else localStorage.setItem("theme", theme);
  } catch {
    // Storage can be unavailable (e.g. blocked); the choice lasts until reload.
  }
  showTheme(theme);
}

function openThemeMenu(focus: "checked" | "first" | "last" = "checked") {
  themeMenu.hidden = false;
  themeButton.setAttribute("aria-expanded", "true");
  const target =
    focus === "first"
      ? themeItems[0]
      : focus === "last"
        ? themeItems[themeItems.length - 1]
        : themeItems.find((item) => item.getAttribute("aria-checked") === "true");
  target?.focus();
}

function closeThemeMenu(returnFocus: boolean) {
  if (themeMenu.hidden) return;
  themeMenu.hidden = true;
  themeButton.setAttribute("aria-expanded", "false");
  if (returnFocus) themeButton.focus();
}

themeButton.addEventListener("click", () => {
  if (themeMenu.hidden) openThemeMenu();
  else closeThemeMenu(false);
});

themeButton.addEventListener("keydown", (event) => {
  if (event.key === "ArrowDown") openThemeMenu("first");
  else if (event.key === "ArrowUp") openThemeMenu("last");
  else return;
  event.preventDefault();
});

for (const item of themeItems) {
  item.addEventListener("click", () => {
    setTheme(item.dataset.themeValue as Theme);
    closeThemeMenu(true);
  });
}

themeMenu.addEventListener("keydown", (event) => {
  const index = themeItems.indexOf(document.activeElement as HTMLButtonElement);
  const move = (to: number) => themeItems[(to + themeItems.length) % themeItems.length].focus();
  switch (event.key) {
    case "ArrowDown":
      move(index + 1);
      break;
    case "ArrowUp":
      move(index - 1);
      break;
    case "Home":
      move(0);
      break;
    case "End":
      move(themeItems.length - 1);
      break;
    case "Escape":
      closeThemeMenu(true);
      break;
    case "Tab":
      closeThemeMenu(false);
      return;
    default:
      return;
  }
  event.preventDefault();
});

document.addEventListener("pointerdown", (event) => {
  const target = event.target as Node;
  if (!themeMenu.contains(target) && !themeButton.contains(target)) closeThemeMenu(false);
});

showTheme((document.documentElement.dataset.theme as Theme | undefined) ?? "auto");

startWorker();
