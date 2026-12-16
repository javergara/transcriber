// What is brought by itself, and the work that waits for its turn.
import type { Call } from "./api.ts";

export type Mode = "manual" | "all" | "folders";

export interface Rule {
  mode: Mode;
  folders: string[];
  /** When it was turned on, in seconds since 1970: older calls only come by hand. */
  since: number;
}

/**
 * The calls to bring now, and those that are done. A call is brought the second time it's seen done: by then it has the
 * name that Transcriber suggests as it ends.
 */
export function chosen(
  calls: Call[],
  rule: Rule,
  handled: ReadonlySet<string>,
  seen: ReadonlySet<string>,
): { now: Call[]; seen: Set<string> } {
  const wanted = calls.filter((c) =>
    rule.mode !== "manual" && c.complete && !handled.has(c.id) && c.created_at + c.duration >= rule.since
    && (rule.mode === "all" || (c.folder !== null && rule.folders.includes(c.folder))));
  return { now: wanted.filter((c) => seen.has(c.id)), seen: new Set(wanted.map((c) => c.id)) };
}

/** Does one thing at a time. If one fails it stops, as the next would probably fail too, and each may cost. */
export class Queue {
  waiting: string[] = [];
  current: string | null = null;
  problem: string | null = null;
  readonly #work: (id: string, signal: AbortSignal) => Promise<void>;
  readonly #changed: () => void;
  #abort = new AbortController();
  #running: Promise<void> | null = null;

  constructor(work: (id: string, signal: AbortSignal) => Promise<void>, changed: () => void) {
    this.#work = work;
    this.#changed = changed;
  }

  add(id: string): void {
    if (id === this.current || this.waiting.includes(id)) return;
    this.waiting.push(id);
    this.#run();
  }

  resume(): void {
    this.problem = null;
    this.#run();
  }

  /** Gives up what is under way and all that waits. */
  clear(): void {
    (this.waiting = []), (this.problem = null);
    this.#abort.abort();
    this.#changed();
  }

  async idle(): Promise<void> {
    while (this.#running) await this.#running;
  }

  #run(): void {
    if (!this.#running && this.problem === null && this.waiting.length > 0) {
      this.#running = this.#next().finally(() => {
        this.#running = null;
        this.#changed();
        this.#run();
      });
    }
    this.#changed();
  }

  async #next(): Promise<void> {
    const id = this.waiting.shift()!;
    const abort = (this.#abort = new AbortController());
    this.current = id;
    try {
      await this.#work(id, abort.signal);
    } catch (e) {
      if (!abort.signal.aborted) {
        this.waiting.unshift(id);
        this.problem = e instanceof Error ? e.message : String(e);
      }
    }
    this.current = null;
  }
}
