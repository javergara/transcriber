// Transcriber's API, on this Mac. It's asked through Node, as the app turns down anything that comes from a page.
import { readFile } from "node:fs/promises";
import { request } from "node:http";
import { homedir } from "node:os";
import { join } from "node:path";

export const PORT = Number(process.env.TRANSCRIBER_API_PORT) || 47814;
/** The folder where the app keeps its things, which can be another, as for the app itself. */
const HOME = process.env.TRANSCRIBER_HOME ?? join(homedir(), "Library/Application Support/Transcriber");
export const KEY_FILE = join(HOME, "api-key");
const PAGE = 100;

export interface Call {
  id: string;
  title: string;
  folder: string | null;
  /** microphone, app, tab, file or podcast. */
  source: string;
  /** Seconds since 1970. */
  created_at: number;
  duration: number;
  language: string | null;
  complete: boolean;
}

export interface Speaker {
  number: number;
  name: string;
  named: boolean;
}

/** A transcript, as `[0:01:10] Ana: …` paragraphs. */
export interface Transcript {
  id: string;
  title: string;
  folder: string | null;
  duration: number;
  language: string | null;
  complete: boolean;
  speakers: Speaker[];
  content: string;
}

export class TranscriberError extends Error {
  /** off: the app is closed or its API is off; key: it was turned down. */
  readonly kind: "off" | "key" | "other";
  constructor(kind: "off" | "key" | "other", message: string) {
    super(message);
    this.kind = kind;
  }
}

export class Transcriber {
  readonly #keyFile: string;
  readonly #port: number;

  constructor(keyFile = KEY_FILE, port = PORT) {
    this.#keyFile = keyFile;
    this.#port = port;
  }

  /** Every call, newest first; `after`, in seconds since 1970. */
  async calls(only: { after?: number } = {}): Promise<Call[]> {
    const all: Call[] = [];
    const after = only.after === undefined ? "" : `&after=${Math.max(0, Math.floor(only.after))}`;
    for (;;) {
      const page = await this.#get<{ transcripts: Call[]; total: number }>(
        `/v1/transcripts?limit=${PAGE}&offset=${all.length}${after}`,
      );
      all.push(...page.transcripts);
      if (page.transcripts.length === 0 || all.length >= page.total) return all;
    }
  }

  async folders(): Promise<string[]> {
    return (await this.#get<{ folders: { name: string }[] }>("/v1/folders")).folders.map((f) => f.name);
  }

  /** A transcript with all of its text. */
  async call(id: string): Promise<Transcript> {
    const path = `/v1/transcripts/${encodeURIComponent(id)}`;
    const pieces: string[] = [];
    let offset: number | null = 0;
    for (;;) {
      const page: Transcript & { next_offset: number | null } = await this.#get(`${path}?offset=${offset}`);
      pieces.push(page.content);
      if (page.next_offset === null || page.next_offset === undefined || page.next_offset <= offset) {
        return { ...page, content: pieces.join("\n\n") };
      }
      offset = page.next_offset;
    }
  }

  async #get<T>(path: string): Promise<T> {
    // read each time: it may have been renewed
    const key = await readFile(this.#keyFile, "utf8").catch(() => {
      throw new TranscriberError("off", "no key yet");
    });
    const headers = { authorization: `Bearer ${key.trim()}`, "x-transcriber-client": "Obsidian" };
    return new Promise((done, failed) => {
      const ask = request({ host: "127.0.0.1", port: this.#port, path, headers, timeout: 20_000 }, (answer) => {
        const parts: Buffer[] = [];
        answer.on("data", (part: Buffer) => parts.push(part));
        answer.on("error", (e) => failed(new TranscriberError("other", e.message)));
        answer.on("end", () => {
          try {
            const body = JSON.parse(Buffer.concat(parts).toString("utf8"));
            if (answer.statusCode === 200) return done(body);
            failed(new TranscriberError(answer.statusCode === 401 ? "key" : "other", String(body.error)));
          } catch {
            failed(new TranscriberError("other", `HTTP ${answer.statusCode}`));
          }
        });
      });
      ask.on("timeout", () => ask.destroy(new Error("no answer")));
      ask.on("error", (e: NodeJS.ErrnoException) =>
        failed(new TranscriberError(e.code === "ECONNREFUSED" ? "off" : "other", e.message)));
      ask.end();
    });
  }
}
