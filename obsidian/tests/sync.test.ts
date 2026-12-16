import assert from "node:assert/strict";
import { test } from "node:test";
import { chosen, Queue } from "../src/sync.ts";

const call = (id: string, extra = {}) => ({ id, title: id, folder: null as string | null, created_at: 1000, duration: 60, complete: true, language: "es", source: "app", ...extra });
const none = new Set<string>();

test("by hand, nothing comes by itself", () => {
  assert.deepEqual(chosen([call("a")], { mode: "manual", folders: [], since: 0 }, none, new Set(["a"])).now, []);
});

test("only what ended after it was turned on, once it has been seen done twice", () => {
  const all = [call("new"), call("old", { created_at: 100 }), call("going", { complete: false }), call("during", { created_at: 480 })];
  const rule = { mode: "all" as const, folders: [], since: 500 };
  const first = chosen(all, rule, none, none);
  assert.deepEqual(first.now, []);
  assert.deepEqual([...first.seen].sort(), ["during", "new"]);
  assert.deepEqual(chosen(all, rule, none, first.seen).now.map((c) => c.id), ["new", "during"]);
});

test("what was brought before, or deleted since, doesn't come again", () => {
  const rule = { mode: "all" as const, folders: [], since: 0 };
  assert.deepEqual(chosen([call("a"), call("b")], rule, new Set(["a"]), new Set(["a", "b"])).now.map((c) => c.id), ["b"]);
});

test("by folder, only those chosen", () => {
  const all = [call("a", { folder: "Acme" }), call("b", { folder: "Otra" }), call("c")];
  const rule = { mode: "folders" as const, folders: ["Acme"], since: 0 };
  assert.deepEqual(chosen(all, rule, none, new Set(["a", "b", "c"])).now.map((c) => c.id), ["a"]);
  // one moved there later counts too
  all[1]!.folder = "Acme";
  assert.deepEqual(chosen(all, rule, new Set(["a"]), new Set(["b"])).now.map((c) => c.id), ["b"]);
});

const tick = () => new Promise((r) => setTimeout(r, 5));

test("one at a time, in order, and each once", async () => {
  const done: string[] = [];
  let busy = 0;
  const queue = new Queue(async (id) => {
    assert.equal(++busy, 1);
    await tick();
    busy--;
    done.push(id);
  }, () => {});
  for (const id of ["a", "b", "a", "c"]) queue.add(id);
  assert.deepEqual([queue.current, queue.waiting], ["a", ["b", "c"]]);
  await queue.idle();
  assert.deepEqual(done, ["a", "b", "c"]);
  assert.equal(queue.current, null);
});

test("a failure stops it, saying why, until it's tried again", async () => {
  let works = false;
  const done: string[] = [];
  const queue = new Queue(async (id) => {
    if (!works) throw new Error("no credit");
    done.push(id);
  }, () => {});
  queue.add("a");
  queue.add("b");
  await queue.idle();
  assert.deepEqual([queue.problem, queue.waiting, done], ["no credit", ["a", "b"], []]);
  queue.add("c"); // it stays stopped: each try may cost
  await queue.idle();
  assert.deepEqual([queue.waiting, done], [["a", "b", "c"], []]);
  works = true;
  queue.resume();
  await queue.idle();
  assert.deepEqual([done, queue.problem], [["a", "b", "c"], null]);
});

test("it can be given up, and what is under way is told", async () => {
  let aborted = false;
  const queue = new Queue((_, signal) => new Promise((_, no) => signal.addEventListener("abort", () => {
    aborted = true;
    no(new Error("cancelled"));
  })), () => {});
  queue.add("a");
  queue.add("b");
  queue.clear();
  await queue.idle();
  assert.deepEqual([aborted, queue.waiting, queue.problem, queue.current], [true, [], null, null]);
});
