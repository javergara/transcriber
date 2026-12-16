#!/usr/bin/env node
// Stands in for Hermes, or any agent that speaks ACP; and for Hermes's one-shot mode.
import { createInterface } from "node:readline";
const args = process.argv.slice(2);
const say = (m) => process.stdout.write(JSON.stringify(m) + "\n");
if (args[0] === "config") {
  process.stdout.write(args[2] === "model.provider" ? "openrouter\n" : "deepseek/deepseek-v4\n");
  process.exit(0);
}
if (args[0] === "chat") {
  let all = "";
  for await (const part of process.stdin) all += part;
  if (all.includes("SLOW")) await new Promise((r) => setTimeout(r, 60000));
  if (all.includes("CRASH")) { process.stderr.write("it broke\n"); process.exit(3); }
  say({ type: "system", subtype: "init" });
  if (all.includes("TOOL")) { say({ type: "tool_use", name: "terminal", input: {} }); await new Promise((r) => setTimeout(r, 60000)); }
  if (all.includes("LIMIT")) { say({ type: "result", exit_code: 2, text: "402 no credit" }); process.exit(2); }
  say({ type: "result", exit_code: 0, text: `## Resumen\n${JSON.stringify({ args, cwd: process.cwd(), length: all.length })}` });
  process.exit(0);
}
const models = { currentModelId: "openrouter:deepseek/v4", availableModels: [{ modelId: "openrouter:deepseek/v4", name: "DeepSeek" }, { modelId: "ollama:qwen", name: "Qwen" }] };
const waiting = new Map();
let turns = 0;
let slow = null;
let next = 100;
for await (const line of createInterface({ input: process.stdin })) {
  const m = JSON.parse(line);
  const answer = (result) => say({ jsonrpc: "2.0", id: m.id, result });
  const update = (u) => say({ jsonrpc: "2.0", method: "session/update", params: { sessionId: "s1", update: u } });
  const text = (t) => update({ sessionUpdate: "agent_message_chunk", content: { type: "text", text: t } });
  if (!m.method) { waiting.get(m.id)?.(m); continue; }
  if (m.method === "initialize") answer({ protocolVersion: 1, agentCapabilities: {}, agentInfo: { name: "fake" } });
  else if (m.method === "session/new") answer({ sessionId: "s1", models: args.includes("--plain") ? undefined : models, cwd: m.params.cwd });
  else if (m.method === "session/set_model") { models.currentModelId = m.params.modelId; answer({}); }
  else if (m.method === "session/cancel") { clearTimeout(slow?.timer); if (slow) say({ jsonrpc: "2.0", id: slow.id, result: { stopReason: "cancelled" } }); slow = null; }
  else if (m.method === "session/prompt") {
    const said = m.params.prompt[0].text;
    turns++;
    if (said.includes("SLOW")) { text("poco a "); slow = { id: m.id, timer: setTimeout(() => {}, 60000) }; continue; }
    if (said.includes("CRASH")) { text("a med"); process.stderr.write("it broke\n"); process.exit(3); }
    if (said.includes("LIMIT")) { say({ jsonrpc: "2.0", id: m.id, error: { code: -32000, message: "402 no credit" } }); continue; }
    if (said.includes("TOOL")) update({ sessionUpdate: "tool_call", toolCallId: "t", title: "read_file: nota.md", kind: "read" });
    if (said.includes("TWICE")) {
      const got = [];
      for (const file of ["uno.md", "dos.md"]) {
        const id = next++;
        waiting.set(id, (r) => { got.push(`${file}:${r.result.outcome.optionId ?? "nada"}`); if (got.length === 2) { text(got.join(" ")); say({ jsonrpc: "2.0", id: m.id, result: { stopReason: "end_turn" } }); } });
        say({ jsonrpc: "2.0", id, method: "session/request_permission", params: { sessionId: "s1", toolCall: { title: `patch: ${file}` },
          options: [{ optionId: "yes", name: "Allow", kind: "allow_once" }, { optionId: "no", name: "Deny", kind: "reject_once" }] } });
      }
      continue;
    }
    if (said.includes("ASK")) {
      const id = next++;
      waiting.set(id, (r) => { text(`elegido ${JSON.stringify(r.result.outcome)}`); say({ jsonrpc: "2.0", id: m.id, result: { stopReason: "end_turn" } }); });
      const diff = { type: "diff", path: "/x/nota.md", oldText: "jueves", newText: "viernes" };
      say({ jsonrpc: "2.0", id, method: "session/request_permission", params: { sessionId: "s1", toolCall: { title: "patch: nota.md", content: [diff] },
        options: [{ optionId: "yes", name: "Allow", kind: "allow_once" }, { optionId: "no", name: "Deny", kind: "reject_once" }] } });
      continue;
    }
    if (said.includes("FILE")) {
      const id = next++;
      waiting.set(id, (r) => { text(`código ${r.error.code}`); say({ jsonrpc: "2.0", id: m.id, result: { stopReason: "end_turn" } }); });
      say({ jsonrpc: "2.0", id, method: "fs/read_text_file", params: { path: "/etc/hosts" } });
      continue;
    }
    update({ sessionUpdate: "agent_thought_chunk", content: { type: "text", text: "pensando" } });
    if (said.includes("MODEL")) text(models.currentModelId);
    else if (said.includes("## ")) text("## Resumen\nHecho.");
    else { text(`turno ${turns}: `); text(said); }
    answer({ stopReason: "end_turn" });
  }
}
