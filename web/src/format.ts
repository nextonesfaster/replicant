// Pure helpers: displaying strings, parsing limits, and the URL state.

import type { Dfa, Limits, Mode } from "./protocol";

/**
 * Quotes a string the way `vk` prints counterexamples (Rust's `{:?}`):
 * backslash escapes for quotes, backslashes, and control characters.
 */
export function quote(input: string): string {
  let out = '"';
  for (const char of input) {
    const code = char.codePointAt(0)!;
    switch (char) {
      case '"':
        out += '\\"';
        break;
      case "\\":
        out += "\\\\";
        break;
      case "\0":
        out += "\\0";
        break;
      case "\t":
        out += "\\t";
        break;
      case "\n":
        out += "\\n";
        break;
      case "\r":
        out += "\\r";
        break;
      default:
        out +=
          code < 0x20 || (code >= 0x7f && code <= 0x9f) || isInvisible(code)
            ? `\\u{${code.toString(16)}}`
            : char;
    }
  }
  return out + '"';
}

// Format characters and separators that would otherwise render as nothing.
function isInvisible(code: number): boolean {
  return /[\p{Cf}\p{Zl}\p{Zp}]/u.test(String.fromCodePoint(code)) || code === 0xad;
}

const UNITS: Record<string, number> = {
  "": 1,
  B: 1,
  KB: 1e3,
  MB: 1e6,
  GB: 1e9,
  KiB: 2 ** 10,
  MiB: 2 ** 20,
  GiB: 2 ** 30,
};

// WebAssembly here is 32-bit, so limits are at most `u32::MAX`.
const MAX = 2 ** 32 - 1;

/** Parses a size limit like `vk`: bytes, a unit such as `MiB`, or `none`. */
export function parseSize(value: string): number | null | Error {
  value = value.trim();
  if (value.toLowerCase() === "none") return null;
  const match = /^(\d+)\s*([A-Za-z]*)$/.exec(value);
  const multiplier = match ? UNITS[match[2]] : undefined;
  if (!match || multiplier === undefined) {
    return new Error("Use bytes, a size such as 64MiB or 10MB, or none");
  }
  const bytes = Number(match[1]) * multiplier;
  return bytes > MAX ? new Error("At most 4GiB in the browser") : bytes;
}

/** Parses a state pair limit: a non-negative integer or `none`. */
export function parseCount(value: string): number | null | Error {
  value = value.trim();
  if (value.toLowerCase() === "none") return null;
  if (!/^\d+$/.test(value)) return new Error("Use a whole number or none");
  const count = Number(value);
  return count > MAX ? new Error("At most 4294967295 in the browser") : count;
}

export function formatSize(bytes: number | null): string {
  if (bytes === null) return "none";
  for (const unit of ["GiB", "MiB", "KiB"]) {
    if (bytes !== 0 && bytes % UNITS[unit] === 0) return `${bytes / UNITS[unit]}${unit}`;
  }
  return String(bytes);
}

export function formatCount(count: number | null): string {
  return count === null ? "none" : String(count);
}

/** The interface state stored in the URL fragment, so links can be shared. */
export interface State {
  left: string;
  right: string;
  mode: Mode;
  test: string;
  dfa: Dfa;
  limits: Record<keyof Limits, string>;
}

const MODES: Mode[] = ["compare", "relation", "subset", "disjoint"];
const DFAS: Dfa[] = ["full", "auto", "lazy"];
const LIMIT_KEYS: (keyof Limits)[] = ["nfa_limit", "dfa_limit", "determinize_limit", "state_limit"];

/** Encodes only what differs from `defaults`, to keep links short. */
export function encodeState(state: State, defaults: State): string {
  const params = new URLSearchParams();
  if (state.mode !== defaults.mode) params.set("mode", state.mode);
  params.set("left", state.left);
  params.set("right", state.right);
  if (state.test) params.set("test", state.test);
  if (state.dfa !== defaults.dfa) params.set("dfa", state.dfa);
  for (const key of LIMIT_KEYS) {
    if (state.limits[key] !== defaults.limits[key]) params.set(key, state.limits[key]);
  }
  return params.toString();
}

export function decodeState(fragment: string, defaults: State): State {
  const params = new URLSearchParams(fragment);
  const mode = params.get("mode") as Mode | null;
  const dfa = params.get("dfa") as Dfa | null;
  const limits = { ...defaults.limits };
  for (const key of LIMIT_KEYS) {
    const value = params.get(key);
    if (value !== null) limits[key] = value;
  }
  return {
    left: params.get("left") ?? defaults.left,
    right: params.get("right") ?? defaults.right,
    mode: mode && MODES.includes(mode) ? mode : defaults.mode,
    test: params.get("test") ?? defaults.test,
    dfa: dfa && DFAS.includes(dfa) ? dfa : defaults.dfa,
    limits,
  };
}
