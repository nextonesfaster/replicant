// Messages between the page and the comparison worker, and the JSON shapes
// produced by the `replicant-wasm` crate (`wasm/src/session.rs`).

export type Dfa = "full" | "auto" | "lazy";
export type Mode = "compare" | "relation" | "subset" | "disjoint";

/** A `null` limit is disabled. */
export interface Limits {
  nfa_limit: number | null;
  dfa_limit: number | null;
  determinize_limit: number | null;
  state_limit: number | null;
}

export interface CompileRequest {
  left: string;
  right: string;
  dfa: Dfa;
  nfa_limit: number | null;
  dfa_limit: number | null;
  determinize_limit: number | null;
}

export interface CompareRequest {
  mode: Mode;
  state_limit: number | null;
}

export interface PatternReport {
  error: string | null;
  lazy: boolean;
  test_match: boolean | null;
}

export interface PatternsReport {
  left: PatternReport;
  right: PatternReport;
}

export type Addition =
  | { status: "found"; input: string }
  | { status: "none" }
  | { status: "unknown"; reason: string };

export type Outcome =
  | {
      mode: "compare";
      equivalent: boolean;
      counterexample: string | null;
      matches: "left" | "right" | null;
    }
  | {
      mode: "relation";
      containment: "equal" | "subset" | "superset" | "incomparable";
      disjoint: boolean;
      left_minus_right: string | null;
      right_minus_left: string | null;
      intersection: string | null;
    }
  | {
      mode: "subset";
      holds: boolean;
      counterexample: string | null;
      addition: Addition | null;
    }
  | { mode: "disjoint"; holds: boolean; counterexample: string | null }
  | { mode: "error"; message: string };

export interface Job {
  id: number;
  compile: CompileRequest;
  compare: CompareRequest;
  test: string | null;
}

export type WorkerMessage =
  | { type: "ready"; defaults: Limits }
  | { id: number; type: "patterns"; report: PatternsReport }
  | { id: number; type: "outcome"; outcome: Outcome | null; ms: number }
  | { id: number; type: "failed"; message: string };
