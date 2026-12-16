// Any other agent that speaks ACP, by its command.
import { tr } from "../i18n.ts";
import { AcpChat } from "./acp.ts";
import { inAFolder, locate, missing, usedATool, words } from "./process.ts";
import type { Agent } from "./types.ts";

export function other(of: { name: string; command: string }): Agent {
  const [program = "", ...args] = words(of.command);
  const path = () => (program ? locate(program) : null);
  const found = () => {
    const at = path();
    if (!at) throw missing(program || of.name);
    return at;
  };
  return {
    id: `other:${of.name}`,
    name: of.name,
    path,
    destination: async () => tr("donde envíe los datos {}", "wherever {} sends it", program.split("/").at(-1) || of.name),
    // the protocol can't take its tools away: it's stopped as soon as it uses one
    summarise: async (prompt, signal) => inAFolder(async (folder) => {
      const chat = await AcpChat.start(found(), args, folder);
      const stop = () => chat.close();
      signal.addEventListener("abort", stop);
      let [answer, used] = ["", ""];
      try {
        if (signal.aborted) throw new Error("cancelled");
        await chat.ask(prompt, (e) => {
          if (e.type === "text") answer += e.text;
          else {
            if (e.type === "permission") e.answer(null);
            used ||= e.title;
            chat.close();
          }
        });
      } catch (e) {
        if (!used) throw e;
      } finally {
        signal.removeEventListener("abort", stop);
        chat.close();
      }
      if (used) throw usedATool(used);
      return answer;
    }),
    async chat(folder) {
      return AcpChat.start(found(), args, folder);
    },
  };
}
