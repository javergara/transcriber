/** What an agent does as it answers. */
export type Event =
  | { type: "text"; text: string }
  | { type: "tool"; title: string }
  | {
    type: "permission";
    title: string;
    detail: string;
    options: { id: string; name: string; allows: boolean }[];
    /** `null` for no answer, which is a no. Only the first counts. */
    answer: (id: string | null) => void;
  };

export interface Models {
  current: string;
  options: { id: string; name: string }[];
}

/** A conversation. One question at a time. */
export interface Chat {
  ask(text: string, on: (event: Event) => void): Promise<"done" | "cancelled">;
  /** Stops the answer under way; the conversation goes on. */
  cancel(): void;
  models(): Promise<Models>;
  /** For this conversation only. */
  setModel(id: string): Promise<void>;
  close(): void;
}

export interface Agent {
  id: string;
  name: string;
  /** Where its program is; `null` if it isn't on this Mac. */
  path(): string | null;
  /** Who gets the text: with the usual model, or with one of a conversation's. */
  destination(model?: string): Promise<string>;
  /** Answers once, on its own: it can't use tools or remember anything, as far as the agent allows it. */
  summarise(prompt: string, signal: AbortSignal): Promise<string>;
  chat(folder: string): Promise<Chat>;
}
