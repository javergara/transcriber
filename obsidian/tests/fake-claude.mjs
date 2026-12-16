#!/usr/bin/env node
// Stands in for Claude Code: says what it was started with, and does what the words it's sent ask for.
import { createInterface } from "node:readline";
const args = process.argv.slice(2);
const say = (m) => process.stdout.write(JSON.stringify(m) + "\n");
const text = (t) => say({ type: "stream_event", event: { type: "content_block_delta", delta: { type: "text_delta", text: t } } });
const end = (extra = {}) => say({ type: "result", subtype: "success", is_error: false, result: "", ...extra });
if (args.includes("json")) {
  let all = "";
  for await (const part of process.stdin) all += part;
  if (all.includes("SLOW")) await new Promise((r) => setTimeout(r, 60000));
  if (all.includes("CRASH")) { process.stderr.write("it broke\n"); process.exit(3); }
  if (all.includes("LIMIT")) { say({ type: "result", is_error: true, result: "You've hit your limit" }); process.exit(1); }
  const env = ["ANTHROPIC_API_KEY", "CLAUDECODE"].filter((k) => process.env[k]);
  say({ type: "result", is_error: false, result: `## Resumen\n${JSON.stringify({ args, env, cwd: process.cwd(), length: all.length })}` });
  process.exit(0);
}
let slow = null;
let turns = 0;
for await (const line of createInterface({ input: process.stdin })) {
  const m = JSON.parse(line);
  if (m.type === "control_request") {
    say({ type: "control_response", response: { subtype: "success", request_id: m.request_id } });
    clearTimeout(slow);
    say({ type: "result", subtype: "error_during_execution", is_error: true });
    continue;
  }
  const said = m.message.content[0].text;
  turns++;
  if (said === "SLOW") { text("poco a "); slow = setTimeout(() => {}, 60000); continue; }
  if (said === "CRASH") { text("a med"); process.stderr.write("it broke\n"); process.exitCode = 3; process.exit(); }
  if (said === "LIMIT") { end({ is_error: true, result: "You've hit your limit" }); continue; }
  if (said === "TOOL") say({ type: "assistant", message: { content: [{ type: "tool_use", name: "Read", input: { file_path: "nota.md" } }] } });
  if (said === "ARGS") { text(args.join(" ")); end(); continue; }
  text(`turno ${turns}: `);
  text(said);
  end();
}
