import type { AnswerEvent, FileInfo } from "./events.ts";

/** What is stored of a conversation: input items of the Responses API. */
export interface Item {
  type: string;
  role?: string;
  content?: { type: string; text?: string }[];
  summary?: { type: string; text?: string }[];
  call_id?: string;
  name?: string;
  arguments?: string;
  output?: string;
  /** Only for this page. The model does not get it. */
  llama_chat?: { files: FileInfo[]; is_error: boolean };
}

export interface ToolPart {
  kind: "tool";
  id: string;
  name: string;
  arguments: string;
  /** Null while the tool runs. */
  output: string | null;
  files: FileInfo[];
  failed: boolean;
}

export type Part =
  | { kind: "text"; text: string }
  | { kind: "reasoning"; text: string }
  | ToolPart;

/** A message as it is shown. */
export type Entry =
  { role: "user"; text: string } | { role: "assistant"; parts: Part[] };

export function toEntries(items: Item[]): Entry[] {
  const entries: Entry[] = [];
  const parts = (): Part[] => {
    const last = entries.at(-1);
    if (last?.role === "assistant") {
      return last.parts;
    }
    const added: Entry = { role: "assistant", parts: [] };
    entries.push(added);
    return added.parts;
  };
  for (const item of items) {
    if (item.type === "message" && item.role === "user") {
      entries.push({ role: "user", text: textOf(item.content) });
    } else if (item.type === "message") {
      parts().push({ kind: "text", text: textOf(item.content) });
    } else if (item.type === "reasoning") {
      const text = textOf(item.content) || textOf(item.summary);
      if (text) {
        parts().push({ kind: "reasoning", text });
      }
    } else if (item.type === "function_call") {
      parts().push(tool(item.call_id, item.name, item.arguments));
    } else if (item.type === "function_call_output") {
      const { files = [], is_error = false } = item.llama_chat ?? {};
      finish(parts(), item.call_id ?? "", item.output ?? "", files, is_error);
    }
  }
  return entries;
}

function textOf(content: Item["content"]): string {
  return (content ?? []).map((part) => part.text ?? "").join("");
}

function tool(id = "", name = "", input = ""): ToolPart {
  return {
    kind: "tool",
    id,
    name,
    arguments: input,
    output: null,
    files: [],
    failed: false,
  };
}

/** Some engines use the same id again, so the first call without a result counts. */
function finish(
  parts: Part[],
  id: string,
  output: string,
  files: FileInfo[],
  failed: boolean,
): void {
  for (const part of parts) {
    if (part.kind === "tool" && part.id === id && part.output === null) {
      part.output = output;
      part.files = files;
      part.failed = failed;
      return;
    }
  }
}

/** Adds what an event brings to the answer. */
export function addEvent(parts: Part[], event: AnswerEvent): void {
  if (event.name === "text" || event.name === "reasoning") {
    const last = parts.at(-1);
    if (last?.kind === event.name) {
      last.text += event.data.delta;
    } else {
      parts.push({ kind: event.name, text: event.data.delta });
    }
  } else if (event.name === "tool_call") {
    const { id, name, arguments: input } = event.data;
    parts.push(tool(id, name, input));
  } else if (event.name === "tool_result") {
    const { id, output, files, is_error } = event.data;
    finish(parts, id, output, files, is_error);
  }
}

/** After a stop, no more results come. */
export function cancelTools(parts: Part[]): void {
  for (const part of parts) {
    if (part.kind === "tool" && part.output === null) {
      part.output = "Cancelled.";
      part.failed = true;
    }
  }
}

/** The part of an answer that a user wants to copy. */
export function answerText(parts: Part[]): string {
  const texts = parts.filter((part) => part.kind === "text");
  return texts.map((part) => part.text).join("\n\n");
}
