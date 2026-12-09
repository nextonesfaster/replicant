// Runs comparisons off the main thread. The page terminates this worker to
// cancel a comparison, so it keeps no state that must survive that.

import init, { defaults, Session } from "./pkg/replicant_wasm.js";
import type { Job, Limits, Outcome, WorkerMessage } from "./protocol";

const post = (message: WorkerMessage) => self.postMessage(message);

// The compiled patterns and last outcome, reused while only the test string
// (or nothing) changes.
let session: { key: string; value: Session } | null = null;
let last: { key: string; outcome: Outcome | null; ms: number } | null = null;

let queue: Job[] = [];
let ready = false;

self.onmessage = async (event: MessageEvent<{ module: WebAssembly.Module } | Job>) => {
  const data = event.data;
  if ("module" in data) {
    await init({ module_or_path: data.module });
    ready = true;
    post({ type: "ready", defaults: JSON.parse(defaults()) as Limits });
    queue.forEach(run);
    queue = [];
  } else if (ready) {
    run(data);
  } else {
    queue.push(data);
  }
};

function run(job: Job) {
  try {
    const compileKey = JSON.stringify(job.compile);
    if (session?.key !== compileKey) {
      session?.value.free();
      session = { key: compileKey, value: new Session(compileKey) };
      last = null;
    }
    post({
      id: job.id,
      type: "patterns",
      report: JSON.parse(session.value.patterns(job.test ?? undefined)),
    });

    const compareKey = JSON.stringify(job.compare);
    if (last?.key !== compareKey) {
      const start = performance.now();
      const outcome = JSON.parse(session.value.compare(compareKey)) as Outcome | null;
      last = { key: compareKey, outcome, ms: performance.now() - start };
    }
    // A reused outcome reports the time it originally took.
    post({ id: job.id, type: "outcome", outcome: last.outcome, ms: last.ms });
  } catch (error) {
    // A Rust panic aborts the module; the page replaces this worker.
    post({ id: job.id, type: "failed", message: String(error) });
  }
}
