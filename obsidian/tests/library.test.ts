import assert from "node:assert/strict";
import { beforeEach, test } from "node:test";
import type { Transcript } from "../src/api.ts";
import { Library, type Vault } from "../src/library.ts";
import { agentPart } from "../src/note.ts";

/** Notes in memory. Properties are found as Obsidian does: from the text. */
class Notes implements Vault {
  files = new Map<string, string>();
  async read(path: string) {
    const text = this.files.get(path);
    if (text === undefined) throw new Error(`no ${path}`);
    return text;
  }
  async create(path: string, text: string) {
    assert.ok(!this.files.has(path), `${path} was there`);
    this.files.set(path, text);
  }
  async change(path: string, f: (text: string) => string) {
    this.files.set(path, f(await this.read(path)));
  }
  exists(path: string) {
    return [...this.files.keys()].some((p) => p.toLowerCase() === path.toLowerCase());
  }
  find(key: string, id: string) {
    return [...this.files].find(([, text]) => text.includes(`${key}: ${JSON.stringify(id)}\n`))?.[0] ?? null;
  }
  properties: [string, Record<string, unknown>][] = [];
  async setProperties(path: string, values: Record<string, unknown>) {
    this.properties.push([path, values]);
  }
}

const TALK = "quería ver contigo el presupuesto del trimestre porque marketing se ha pasado un doce por ciento y hay que recortar la campaña de enero antes de la reunión del jueves";
const call: Transcript & { created_at: number } = {
  id: "live-1", title: "Presupuesto: enero", folder: "Acme/2027", duration: 900, language: "es", complete: true,
  speakers: [{ number: 0, name: "Ana", named: true }, { number: 1, name: "Speaker 2", named: false }],
  content: `[0:00:00] Ana: ${TALK}`, created_at: new Date(2026, 11, 16, 14, 6).getTime() / 1000,
};
let vault: Notes;
let library: Library;
beforeEach(() => {
  vault = new Notes();
  library = new Library(vault, () => "Transcriber");
});
const NOTE = "Transcriber/Acme 2027/2026-12-16 Presupuesto enero.md";
const TEXT = "Transcriber/Acme 2027/2026-12-16 Presupuesto enero (transcripción).md";

test("a call becomes two notes, in its folder", async () => {
  const { path, enough } = await library.bring(call);
  assert.deepEqual([path, enough], [NOTE, true]);
  assert.deepEqual([...vault.files.keys()].sort(), [TEXT, NOTE].sort());
  assert.ok((await vault.read(NOTE)).includes("[[2026-12-16 Presupuesto enero (transcripción)]]"));
  assert.ok((await vault.read(TEXT)).includes("**Ana** · 0:00\nquería ver"));
  // only people who were given a name are somebody
  assert.ok(!(await vault.read(NOTE)).includes("Speaker 2"));
});

test("one that's there already isn't made again, wherever it was moved to", async () => {
  await library.bring(call);
  vault.files.set("Otro sitio/Mi nombre.md", await vault.read(NOTE) + "lo mío");
  vault.files.delete(NOTE);
  assert.equal((await library.bring(call)).path, "Otro sitio/Mi nombre.md");
  assert.ok((await vault.read("Otro sitio/Mi nombre.md")).endsWith("lo mío"));
  assert.equal(vault.files.size, 2);
});

test("two with the same name don't step on each other, nor on the user's", async () => {
  vault.files.set(NOTE.toLowerCase(), "del usuario");
  assert.equal((await library.bring(call)).path, NOTE.replace(".md", " 2.md"));
  assert.equal((await library.bring({ ...call, id: "live-2" })).path, NOTE.replace(".md", " 3.md"));
  assert.equal(vault.files.get(NOTE.toLowerCase()), "del usuario");
  // and each links to its own transcript
  assert.ok((await vault.read(NOTE.replace(".md", " 3.md"))).includes("enero 3 (transcripción)]]"));
});

test("without a folder it goes to the top one, and a greeting is told", async () => {
  const short = await library.bring({ ...call, folder: null, content: "[0:00:00] Ana: hola" });
  assert.deepEqual([short.path, short.enough], ["Transcriber/2026-12-16 Presupuesto enero.md", false]);
});

test("a summary is written over the one before, and who wrote it", async () => {
  await library.bring(call);
  await library.writeSummary(NOTE, "## Resumen\nUno. ![x](https://a.b)", "Claude Code", null);
  const first = agentPart(await vault.read(NOTE))!;
  assert.ok(first.text.startsWith("## Resumen\nUno.") && !first.text.includes("!["));
  assert.deepEqual(vault.properties.at(-1), [NOTE, { "resumido-por": "Claude Code" }]);
  await library.writeSummary(NOTE, "## Resumen\nDos.", "Hermes", first.text);
  assert.equal(agentPart(await vault.read(NOTE))!.text, "## Resumen\nDos.");
});

test("what the user changes while the agent works isn't lost", async () => {
  await library.bring(call);
  await library.writeSummary(NOTE, "## Accionables\n- [ ] Pedir", "Hermes", null);
  const before = agentPart(await vault.read(NOTE))!.text;
  await vault.change(NOTE, (t) => t.replace("[ ]", "[x]"));
  await assert.rejects(library.writeSummary(NOTE, "## Resumen\nOtro.", "Hermes", before));
  assert.ok((await vault.read(NOTE)).includes("- [x] Pedir"));
});

test("the transcript is brought up to date, and not if the user changed it, unless they say so", async () => {
  await library.bring(call);
  const renamed = { ...call, folder: "Otra", speakers: [{ number: 0, name: "Ana López", named: true }], content: `[0:00:00] Ana López: ${TALK}` };
  assert.equal(await library.refresh(renamed, false), "done");
  assert.ok((await vault.read(TEXT)).includes("**Ana López**"));
  assert.deepEqual(vault.properties.at(-1)![1]["participantes"], ["[[Ana López]]"]);
  await vault.change(TEXT, (t) => t.replace("trimestre", "semestre"));
  assert.equal(await library.refresh(call, false), "edited");
  assert.ok((await vault.read(TEXT)).includes("semestre"));
  assert.equal(await library.refresh(call, true), "done");
  assert.ok((await vault.read(TEXT)).includes("trimestre"));
  // one whose transcript was deleted gets it again
  vault.files.delete(TEXT);
  assert.equal(await library.refresh(call, false), "done");
  assert.ok(vault.files.has(TEXT));
});

test("an agent reads what was said, even with Transcriber closed", async () => {
  await library.bring(call);
  assert.ok((await library.said(NOTE))!.includes("marketing"));
  await vault.change(NOTE, (t) => `${t}lo mío`);
  const all = await library.forAgent(NOTE);
  assert.ok(all.includes("marketing") && all.includes("lo mío") && !all.includes("transcriber-id"));
  // any note will do; and the transcript itself
  vault.files.set("Otra.md", "---\na: 1\n---\ntexto");
  assert.equal(await library.forAgent("Otra.md"), "texto");
  assert.equal(await library.said("Otra.md"), null);
  assert.ok((await library.forAgent(TEXT)).includes("marketing"));
});
