import assert from "node:assert/strict";
import { test } from "node:test";
import { addAtEnd, agentPart, callNote, harmless, isEnough, putAgentPart, safeName, transcriptText, withoutFrontmatter } from "../src/note.ts";

test("names are fit for any file system and for links", () => {
  assert.equal(safeName("Reunión: precios / 2027 [borrador] #1 ^a |b"), "Reunión precios 2027 borrador 1 a b");
  assert.equal(safeName("Slack, 18:05"), "Slack, 18.05");
  assert.equal(safeName("..oculta."), "oculta");
  assert.equal(safeName(" \n "), "Transcriber");
  assert.equal(safeName("á".repeat(300)).length, 100);
  assert.equal(safeName("../../etc/passwd"), "etc passwd");
});

const page = {
  content: "[0:00:04] Ana: Hola: ¿me oyes?\n\n[0:01:10] Speaker 2: Sí.\n\n[1:02:03] sin nadie: aquí",
  speakers: [{ number: 0, name: "Ana", named: true }, { number: 1, name: "Speaker 2", named: false }],
};

test("the transcript says who speaks and when", () => {
  assert.equal(transcriptText(page), "**Ana** · 0:04\nHola: ¿me oyes?\n\n**Speaker 2** · 1:10\nSí.\n\n1:02:03\nsin nadie: aquí");
});

test("nothing said in a call can do anything in a note", () => {
  const said = { content: "[0:00:00] <% tp.system.run() %> [[Nota]] ![x](https://a.b/c) `dv` #etiqueta %%oculto%% $x$", speakers: [] };
  const text = transcriptText(said);
  for (const bad of ["<%", "[[", "![", "%%"]) assert.ok(!text.includes(bad), `${bad} in ${text}`);
  assert.ok(!/(^|[^\\])[#`$]/.test(text), text);
});

test("an answer keeps its Markdown, without what runs or loads", () => {
  const answer = "## Resumen\n- [ ] **Pedir** `clave`\n[web](https://a.b)\n![](https://a.b/?q=secreto)\n![[Privada]]\n<img src=x>\n```dataviewjs\ndv.x()\n```\n<%* await x %>\n%% nota %%";
  const safe = harmless(answer);
  assert.ok(safe.startsWith("## Resumen\n- [ ] **Pedir** `clave`\n[web](https://a.b)"));
  assert.ok(!safe.includes("![") && !/(^|[^\\])</.test(safe) && !safe.includes("```dataviewjs") && !safe.includes("%%"), safe);
});

const details = {
  id: "live-1",
  title: "Login con Google",
  date: new Date(2026, 11, 16, 14, 6),
  seconds: 1860,
  folder: "Acme",
  people: ["Ana", 'Luis "el [jefe]"'],
  transcript: "2026-12-16 Login con Google (transcripción)",
};

test("the note of a call has what it is, and room for the user", () => {
  const note = callNote(details);
  assert.ok(note.startsWith("---\ntranscriber-id: \"live-1\"\n"));
  assert.match(note, /2026-12-16T14:06/);
  assert.match(note, /"\[\[Ana\]\]"/);
  assert.match(note, /"\[\[Luis el jefe\]\]"/);
  assert.match(note, /"\[\[2026-12-16 Login con Google \(transcripción\)\]\]"/);
  assert.equal(agentPart(note), null);
  assert.equal(withoutFrontmatter(note).includes("transcriber-id"), false);
});

test("the agent's part is replaced, and only that", () => {
  const first = putAgentPart(callNote(details) + "lo mío\n", "## Resumen\nUno.");
  assert.ok(first.indexOf("Uno.") < first.indexOf("lo mío"));
  assert.deepEqual([agentPart(first)!.text, agentPart(first)!.edited], ["## Resumen\nUno.", false]);
  const moved = `arriba\n${first}abajo\n`;
  const second = putAgentPart(moved, "## Resumen\nDos $& $1.");
  assert.ok(second.includes("Dos $& $1.") && !second.includes("Uno."));
  assert.ok(second.startsWith("arriba\n") && second.includes("lo mío") && second.endsWith("abajo\n"));
});

test("what is inserted goes last, where it's the user's", () => {
  const note = putAgentPart(callNote(details), "## Resumen\nUno.");
  assert.ok(addAtEnd(note, "Dos. $&").endsWith("## Mis notas\n\nDos. $&\n"));
  assert.ok(!agentPart(addAtEnd(note, "Dos."))!.edited);
  assert.equal(addAtEnd("", "a"), "a\n");
});

test("it's known when the user has changed the agent's part", () => {
  const note = putAgentPart(callNote(details), "## Accionables\n- [ ] Pedir");
  assert.equal(agentPart(note.replace("[ ]", "[x]"))!.edited, true);
  // with its end deleted, it isn't known what is whose: nothing is taken for the agent's
  const broken = note.replace(/%% transcriber:end %%\n?/, "");
  assert.equal(agentPart(broken), null);
  assert.ok(putAgentPart(broken, "nuevo").includes("- [ ] Pedir"));
});

test("a greeting isn't worth a summary", () => {
  assert.equal(isEnough({ content: "[0:00:00] Ana: hola, luego te llamo", speakers: page.speakers }), false);
  assert.equal(isEnough({ content: `[0:00:00] ${"palabra ".repeat(30)}`, speakers: [] }), true);
  assert.equal(isEnough({ content: `[0:00:00] ${"予算".repeat(30)}`, speakers: [] }), true);
});
