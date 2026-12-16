// Calls as notes: making them, finding them again, and changing only what is the plugin's.
import type { Transcript } from "./api.ts";
import { tr } from "./i18n.ts";
import {
  agentPart, callNote, day, type Details, harmless, ID, isEnough, properties, putAgentPart, safeName, TRANSCRIPT_OF,
  transcriptNote, transcriptText, withoutFrontmatter,
} from "./note.ts";

/** What is needed of Obsidian. */
export interface Vault {
  read(path: string): Promise<string>;
  /** Makes a note, and the folders it goes in. */
  create(path: string, text: string): Promise<void>;
  /** Changes a note in one step. */
  change(path: string, f: (text: string) => string): Promise<void>;
  exists(path: string): boolean;
  /** The note with this property, wherever it is. */
  find(key: string, value: string): string | null;
  setProperties(path: string, values: Record<string, unknown>): Promise<void>;
}

export type Whole = Transcript & { created_at: number };

const nameOf = (path: string) => path.split("/").at(-1)!.replace(/\.md$/, "");

export class Library {
  readonly #vault: Vault;
  readonly #root: () => string;

  constructor(vault: Vault, root: () => string) {
    (this.#vault = vault), (this.#root = root);
  }

  find(id: string): string | null {
    return this.#vault.find(ID, id);
  }

  #details(call: Whole, transcript: string): Details {
    const people = call.speakers.filter((s) => s.named).map((s) => s.name);
    const date = new Date(call.created_at * 1000);
    return { id: call.id, title: call.title, date, seconds: call.duration, folder: call.folder, people, transcript };
  }

  /** Makes a call's notes, or finds them. `enough`: it's worth a summary. */
  async bring(call: Whole): Promise<{ path: string; enough: boolean }> {
    const enough = isEnough(call);
    const known = this.find(call.id);
    if (known) return { path: known, enough };
    const folder = [this.#root(), ...(call.folder ? [safeName(call.folder)] : [])].join("/");
    const title = `${day(new Date(call.created_at * 1000))} ${safeName(call.title)}`;
    const both = (n: number) => {
      const name = n === 1 ? title : `${title} ${n}`;
      return [`${folder}/${name}.md`, `${folder}/${name} (${tr("transcripción", "transcript")}).md`] as const;
    };
    let n = 1;
    while (both(n).some((p) => this.#vault.exists(p))) n++;
    const [path, transcript] = both(n);
    const old = this.#vault.find(TRANSCRIPT_OF, call.id);
    if (!old) await this.#vault.create(transcript, transcriptNote(call.id, call));
    await this.#vault.create(path, callNote(this.#details(call, nameOf(old ?? transcript))));
    return { path, enough };
  }

  /** Brings what changed in Transcriber since: names of speakers, its folder, the words. */
  async refresh(call: Whole, evenIfEdited: boolean): Promise<"done" | "edited"> {
    const note = this.find(call.id);
    if (!note) throw new Error(tr("La nota de esta llamada ya no está.", "This call's note is gone."));
    let path = this.#vault.find(TRANSCRIPT_OF, call.id);
    if (path) {
      const part = agentPart(await this.#vault.read(path));
      if ((!part || part.edited) && !evenIfEdited) return "edited";
      await this.#vault.change(path, (text) => putAgentPart(text, transcriptText(call)));
    } else {
      path = note.replace(/\.md$/, ` (${tr("transcripción", "transcript")}).md`);
      await this.#vault.create(path, transcriptNote(call.id, call));
    }
    await this.#vault.setProperties(note, properties(this.#details(call, nameOf(path))));
    return "done";
  }

  /** What the agent wrote in a note, if it has. */
  async summary(path: string): Promise<{ text: string; edited: boolean } | null> {
    return agentPart(await this.#vault.read(path));
  }

  /** Writes a summary in the place of `over`, what was there when it was asked for: if it's another now, it's the user's. */
  async writeSummary(path: string, answer: string, by: string, over: string | null): Promise<void> {
    await this.#vault.change(path, (text) => {
      if ((agentPart(text)?.text ?? null) !== over) {
        throw new Error(tr("Cambiaste el resumen mientras se hacía, así que se dejó como está.",
          "You changed the summary as it was being made, so it was left as it is."));
      }
      return putAgentPart(text, harmless(answer));
    });
    await this.#vault.setProperties(path, { [tr("resumido-por", "summarised-by")]: by });
  }

  /** What was said in a note's call; `null` if it isn't a call's. */
  async said(path: string): Promise<string | null> {
    const id = this.#id(await this.#vault.read(path));
    const transcript = id && this.#vault.find(TRANSCRIPT_OF, id);
    if (!transcript) return null;
    return withoutMarks(await this.#vault.read(transcript));
  }

  /** A note as an agent reads it, with what was said if it's a call's. */
  async forAgent(path: string): Promise<string> {
    const note = withoutMarks(await this.#vault.read(path));
    const said = await this.said(path);
    return said ? `${note}\n\n# ${tr("Transcripción", "Transcript")}\n\n${said}` : note;
  }

  #id(note: string): string | null {
    return new RegExp(`^---\\n(?:.*\\n)*?${ID}: *"?([^"\\n]+)"?\\n`).exec(note)?.[1] ?? null;
  }
}

function withoutMarks(note: string): string {
  return withoutFrontmatter(note).replace(/^%% transcriber:.*%%\n?/gm, "").trim();
}
