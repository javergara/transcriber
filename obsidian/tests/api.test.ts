import assert from "node:assert/strict";
import { createServer, type IncomingMessage } from "node:http";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, beforeEach, test } from "node:test";
import { Transcriber, TranscriberError } from "../src/api.ts";

const home = mkdtempSync(join(tmpdir(), "transcriber-api-"));
const keyFile = join(home, "api-key");
let key = "one";
const asked: IncomingMessage[] = [];
/** A stand-in for the app: 230 calls, and one whose text comes in three pages. */
const server = createServer((request, response) => {
  asked.push(request);
  const url = new URL(request.url!, "http://x");
  const say = (status: number, body: unknown) => {
    response.writeHead(status, { "content-type": "application/json" });
    response.end(JSON.stringify(body));
  };
  if (request.headers.origin) return say(403, { error: "only programs on this Mac can connect" });
  if (request.headers.authorization !== `Bearer ${key}`) return say(401, { error: "the key is wrong" });
  if (url.pathname === "/v1/folders") return say(200, { folders: [{ name: "Acme", transcripts: 2 }] });
  if (url.pathname === "/v1/transcripts") {
    const [offset, limit] = [Number(url.searchParams.get("offset")), Number(url.searchParams.get("limit"))];
    const after = Number(url.searchParams.get("after") ?? 0);
    const all = Array.from({ length: 230 }, (_, i) => ({ id: `c${i}`, created_at: 1000 - i })).filter((c) => c.created_at >= after);
    return say(200, { transcripts: all.slice(offset, offset + limit), total: all.length });
  }
  if (url.pathname === "/v1/transcripts/a%20b") {
    const at = Number(url.searchParams.get("offset") ?? 0);
    return say(200, { id: "a b", title: "Larga", content: `parte ${at}`, next_offset: at < 2 ? at + 1 : null });
  }
  say(404, { error: "there's no transcript with that id" });
});
await new Promise<void>((ready) => server.listen(0, "127.0.0.1", ready));
const address = server.address();
const port = typeof address === "object" ? address!.port : 0;
const app = new Transcriber(keyFile, port);

beforeEach(() => {
  key = "one";
  writeFileSync(keyFile, "one\n");
  asked.length = 0;
});
after(() => {
  server.close();
  rmSync(home, { recursive: true });
});

const refused = async (what: Promise<unknown>) => {
  const e = await what.then(() => assert.fail("it worked"), (e: unknown) => e);
  assert.ok(e instanceof TranscriberError);
  return e;
};

test("every call is listed, however many there are", async () => {
  const all = await app.calls();
  assert.deepEqual([all.length, all[0]!.id, all[229]!.id], [230, "c0", "c229"]);
  assert.equal((await app.calls({ after: 999 })).length, 2);
  assert.equal(asked[0]!.headers["x-transcriber-client"], "Obsidian");
});

test("a long transcript comes whole", async () => {
  const call = await app.call("a b");
  assert.deepEqual([call.title, call.content], ["Larga", "parte 0\n\nparte 1\n\nparte 2"]);
});

test("the key is read each time, so that renewing it needs nothing else", async () => {
  assert.deepEqual(await app.folders(), ["Acme"]);
  key = "two";
  assert.equal((await refused(app.folders())).kind, "key");
  writeFileSync(keyFile, "two");
  assert.deepEqual(await app.folders(), ["Acme"]);
});

test("what goes wrong is told apart", async () => {
  assert.equal((await refused(new Transcriber(join(home, "gone"), port).folders())).kind, "off");
  assert.equal((await refused(new Transcriber(keyFile, 1).folders())).kind, "off");
  const gone = await refused(app.call("nope"));
  assert.deepEqual([gone.kind, gone.message], ["other", "there's no transcript with that id"]);
});
