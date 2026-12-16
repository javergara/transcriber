// The notes, as text: what goes in them, and which part of them is whose.
import type { Transcript } from "./api.ts";
import { tr } from "./i18n.ts";

type Said = Pick<Transcript, "content" | "speakers">;

/** A title as a file's name that can be linked to. */
export function safeName(title: string): string {
  const plain = title.replace(/(\d):(?=\d)/g, "$1.").replace(/[\p{Cc}\\/:*?"<>|#^[\]]/gu, " ").replace(/\s+/g, " ").trim();
  const name = [...plain.replace(/^[.\s]+/, "")].slice(0, 100).join("").replace(/[.\s]+$/, "");
  return name || "Transcriber";
}

const clock = (time: string) => time.replace(/^0:0?/, "");

/** Each paragraph's time, speaker and words. */
function paragraphs({ content, speakers }: Said): { at: string; who: string | null; text: string }[] {
  const names = speakers.map((s) => s.name).sort((a, b) => b.length - a.length);
  return content.split("\n\n").filter(Boolean).map((paragraph) => {
    const [, at = "", rest = paragraph] = /^\[(\d+:\d\d:\d\d)\] ?([\s\S]*)$/.exec(paragraph) ?? [];
    // only a known name: someone may say "one thing: …"
    const who = names.find((n) => rest.startsWith(`${n}: `)) ?? null;
    return { at: clock(at), who, text: who ? rest.slice(who.length + 2) : rest };
  });
}

/** What was said, as nothing but text: it can't link, load or run anything. */
function plain(text: string): string {
  return text.replace(/[\\`*_#$[\]~|]/g, "\\$&").replace(/</g, "&lt;").replace(/([%=])(?=\1)/g, "$1\\");
}

export function transcriptText(said: Said): string {
  const one = (p: ReturnType<typeof paragraphs>[number]) =>
    `${p.who ? `**${plain(p.who)}** · ` : ""}${p.at}\n${plain(p.text)}`;
  return paragraphs(said).map(one).join("\n\n");
}

/** An agent's answer, with its Markdown but without what would load something, show another note, or run. */
export function harmless(answer: string): string {
  return answer
    .replace(/^([ \t>]*(?:`{3,}|~{3,})).*$/gm, "$1")
    .replace(/`(\s*)(\$?=)/g, "`$1\u200b$2") // Dataview runs these
    .replace(/!\[/g, "!\\[")
    .replace(/<(?=[%!/a-z])/gi, "&lt;") // a backslash wouldn't stop Templater
    .replace(/%%+/g, "%")
    .trim();
}

/** Less than this is a greeting, or a call that didn't go through. */
const ENOUGH = 25;

export function isEnough(said: Said): boolean {
  const text = paragraphs(said).map((p) => p.text).join(" ");
  const together = /[\u3040-\u30ff\u4e00-\u9fff]/g; // where words aren't written apart
  const words = text.replace(together, " ").split(/\s+/).filter((w) => /[\p{L}\p{N}]/u.test(w)).length;
  return words + (text.match(together)?.length ?? 0) / 2 >= ENOUGH;
}

export const ID = "transcriber-id";
export const TRANSCRIPT_OF = "transcriber-transcript";

export interface Details {
  id: string;
  title: string;
  date: Date;
  seconds: number;
  folder: string | null;
  people: string[];
  /** The name of the note with all that was said. */
  transcript: string;
}

const two = (n: number) => String(n).padStart(2, "0");
export const day = (d: Date) => `${d.getFullYear()}-${two(d.getMonth() + 1)}-${two(d.getDate())}`;

export function length(seconds: number): string {
  const minutes = Math.max(1, Math.round(seconds / 60));
  return minutes < 60 ? `${minutes} min` : `${Math.floor(minutes / 60)} h ${minutes % 60} min`;
}

/** What is known of a call, as the note's properties. */
export function properties(d: Details): Record<string, string | string[]> {
  const link = (name: string) => `[[${safeName(name)}]]`;
  return {
    [ID]: d.id,
    [tr("fecha", "date")]: `${day(d.date)}T${two(d.date.getHours())}:${two(d.date.getMinutes())}`,
    [tr("duración", "length")]: length(d.seconds),
    ...(d.folder ? { [tr("carpeta", "folder")]: d.folder } : {}),
    ...(d.people.length ? { [tr("participantes", "people")]: d.people.map(link) } : {}),
    [tr("transcripción", "transcript")]: link(d.transcript),
  };
}

function frontmatter(values: Record<string, string | string[]>): string {
  return `---\n${Object.entries(values).map(([k, v]) => `${k}: ${JSON.stringify(v)}`).join("\n")}\n---\n`;
}

/** A call's note before any agent has worked on it. */
export function callNote(d: Details): string {
  return `${frontmatter(properties(d))}\n## ${tr("Mis notas", "My notes")}\n\n`;
}

/** The note with all that was said. */
export function transcriptNote(id: string, said: Said): string {
  return putAgentPart(frontmatter({ [TRANSCRIPT_OF]: id }), transcriptText(said));
}

export function withoutFrontmatter(note: string): string {
  return note.replace(/^---\n[\s\S]*?\n---\n/, "");
}

// What the plugin writes is between two comments, which Obsidian doesn't show. The first has a print of what was written,
// to know whether the user has changed it since.

const PART = /%% transcriber:begin (\w+) %%\n([\s\S]*?)\n%% transcriber:end %%\n?/;

function print(text: string): string {
  let hash = 0x811c9dc5;
  for (let i = 0; i < text.length; i++) hash = Math.imul(hash ^ text.charCodeAt(i), 0x01000193) >>> 0;
  return hash.toString(36);
}

/** Adds something of the user's, after all there is. */
export function addAtEnd(note: string, text: string): string {
  return `${note.trim() ? `${note.trimEnd()}\n\n` : ""}${text}\n`;
}

/** What the plugin wrote in a note, if it's there whole. */
export function agentPart(note: string): { text: string; edited: boolean } | null {
  const found = PART.exec(note);
  return found ? { text: found[2]!, edited: print(found[2]!) !== found[1] } : null;
}

/** Puts it in the place of what was written before, or above everything else. */
export function putAgentPart(note: string, text: string): string {
  const part = `%% transcriber:begin ${print(text)} %%\n${text}\n%% transcriber:end %%\n`;
  if (PART.test(note)) return note.replace(PART, () => part);
  const body = withoutFrontmatter(note);
  const head = note.slice(0, note.length - body.length);
  return `${head}\n${part}${body}`;
}
