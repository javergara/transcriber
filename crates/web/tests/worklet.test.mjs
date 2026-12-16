// What a browser's audio thread does with the sound of a tab, with stand-ins for the browser's own parts.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";

const code = readFileSync(new URL("../../../extension/worklet.js", import.meta.url), "utf8");

/** The processor the worklet registers, and the blocks it hands over. */
function start() {
  const sent = [];
  class AudioWorkletProcessor {
    port = { postMessage: (buffer, moved) => {
      assert.deepEqual(moved, [buffer]); // handed over, not copied
      sent.push(new Float32Array(buffer));
    } };
  }
  let Processor;
  new Function("registerProcessor", "AudioWorkletProcessor", code)((name, p) => {
    assert.equal(name, "send");
    Processor = p;
  }, AudioWorkletProcessor);
  return { processor: new Processor(), sent };
}

const block = (value) => new Float32Array(128).fill(value);

test("sound is handed over 2048 samples at a time, in order", () => {
  const { processor, sent } = start();
  for (let i = 0; i < 33; i++) assert.equal(processor.process([[block(i / 100)]]), true);
  assert.equal(sent.length, 2);
  assert.ok(sent.every((s) => s.length === 2048));
  assert.ok(Math.abs(sent[0][0]) < 1e-6 && Math.abs(sent[0][2047] - 0.15) < 1e-6);
  assert.ok(Math.abs(sent[1][0] - 0.16) < 1e-6 && Math.abs(sent[1][2047] - 0.31) < 1e-6);
});

test("every channel counts the same", () => {
  const { processor, sent } = start();
  for (let i = 0; i < 16; i++) processor.process([[block(0.5), block(-0.1)]]);
  assert.ok(sent[0].every((s) => Math.abs(s - 0.2) < 1e-6));
});

test("a tab that plays nothing is silence, and time goes on", () => {
  const { processor, sent } = start();
  for (let i = 0; i < 8; i++) processor.process([[block(0.5)]]);
  for (let i = 0; i < 8; i++) processor.process([[]]);
  assert.equal(sent.length, 1);
  assert.ok(sent[0][1023] === 0.5 && sent[0].subarray(1024).every((s) => s === 0));
});
