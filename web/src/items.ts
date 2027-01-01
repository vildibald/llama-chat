import type { AnswerEvent, FileInfo, Question, Source } from "./events.ts";

export const fileUrl = (id: string): string =>
  `/api/files/${encodeURIComponent(id)}`;

/** What a message can want instead of an answer in text. The page once had modes for that. */
export type Makes = "image" | "video";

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
  llama_chat?: {
    files?: FileInfo[];
    videos?: string[];
    /** The one that a tool used. */
    model?: string;
    sources?: Source[];
    is_error?: boolean;
    /** What the message wants, if it is not for a chat model. */
    media?: { kind: Makes };
  };
}

export interface ToolPart {
  kind: "tool";
  id: string;
  name: string;
  arguments: string;
  /** Null while the tool runs. */
  output: string | null;
  files: FileInfo[];
  /** The ids of videos. */
  videos: string[];
  /** The one that made the files or videos, if the tool uses models. */
  model: string;
  /** The web pages that the tool has found or read. */
  sources: Source[];
  failed: boolean;
  /** What the user has to answer before the tool runs. */
  question: Question | null;
}

export type Part =
  | { kind: "text"; text: string }
  | { kind: "reasoning"; text: string }
  | { kind: "media"; files: FileInfo[]; videos: string[] }
  | ToolPart;

/** A picture of the user. It has no file until the server has stored it. */
export interface Shown {
  url: string;
  name: string;
  file?: FileInfo;
}

/** A document of the user, also one that is not stored yet. */
export type Attached = Omit<FileInfo, "id"> & { id?: string };

/** What a user can do with a picture of a conversation. */
export interface PictureActions {
  /** Attaches it to the next message. */
  use: (file: FileInfo) => void;
  /** Opens it in the editor. */
  edit: (file: FileInfo) => void;
}

export const shown = (file: FileInfo): Shown => ({
  url: fileUrl(file.id),
  name: file.name,
  file,
});

/** The files of a message of the user as they are shown. */
export function sortOut(files: FileInfo[]): {
  pictures: Shown[];
  documents: Attached[];
} {
  const isDocument = ({ chars }: FileInfo): boolean => chars !== undefined;
  return {
    pictures: files.filter((file) => !isDocument(file)).map(shown),
    documents: files.filter(isDocument),
  };
}

/** A message as it is shown. */
export type Entry =
  | {
      role: "user";
      text: string;
      pictures: Shown[];
      documents: Attached[];
      makes?: Makes;
    }
  | { role: "assistant"; parts: Part[] };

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
      const files = sortOut(item.llama_chat?.files ?? []);
      const makes = item.llama_chat?.media?.kind;
      const text = textOf(item.content);
      entries.push({ role: "user", text, ...files, ...(makes && { makes }) });
    } else if (item.type === "message" && item.llama_chat) {
      const { files = [], videos = [] } = item.llama_chat;
      parts().push({ kind: "media", files, videos });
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
      const { files, videos, model, sources, is_error } = item.llama_chat ?? {};
      finish(parts(), item.call_id ?? "", {
        output: item.output ?? "",
        files: files ?? [],
        videos: videos ?? [],
        model: model ?? "",
        sources: sources ?? [],
        failed: is_error ?? false,
      });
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
    videos: [],
    model: "",
    sources: [],
    failed: false,
    question: null,
  };
}

/** Some engines use the same id again, so the first call without a result counts. */
function finish(
  parts: Part[],
  id: string,
  result: Pick<
    ToolPart,
    "output" | "files" | "videos" | "model" | "sources" | "failed"
  >,
): void {
  for (const part of parts) {
    if (part.kind === "tool" && part.id === id && part.output === null) {
      Object.assign(part, result, { question: null });
      return;
    }
  }
}

const MAKING = "The picture is being made…";
const EDITING = "The picture is being edited…";

/** What to say until the picture is there that a message wants. Empty for all else. */
export function pictureWork(entry: Entry | undefined): string {
  if (entry?.role !== "user" || entry.makes !== "image") {
    return "";
  }
  return entry.pictures.length > 0 ? EDITING : MAKING;
}

/** The same for a call of a tool that takes a while. */
export function toolWork(part: Part): string {
  if (part.kind !== "tool" || part.output !== null) {
    return "";
  }
  const texts: Record<string, string> = {
    media__make_image: MAKING,
    media__edit_image: EDITING,
    web__search: "Searching the web…",
    web__read: "Reading a page…",
  };
  return texts[part.name] ?? "";
}

/** The note about the user that a call has saved. Empty for all else. */
export function noted(part: ToolPart): string {
  if (part.name !== "memory__save" || part.output === null || part.failed) {
    return "";
  }
  return textIn(part, "text");
}

function textIn(part: ToolPart, name: string): string {
  const value = (JSON.parse(part.arguments) as Record<string, unknown>)[name];
  return typeof value === "string" ? value : "";
}

/** What a call has done on the web. Null for all else. */
export function browsed(
  part: ToolPart,
): { words: string; pages: (Source & { host: string })[] } | null {
  const isSearch = part.name === "web__search";
  if (part.output === null || part.failed) {
    return null;
  }
  if (!isSearch && part.name !== "web__read") {
    return null;
  }
  const pages = part.sources.flatMap((source) => {
    // Nothing that could run a script.
    if (!/^https?:\/\//.test(source.url) || !URL.canParse(source.url)) {
      return [];
    }
    const { host } = new URL(source.url);
    return [{ ...source, host: host.replace(/^www\./, "") }];
  });
  return { words: isSearch ? textIn(part, "words") : "", pages };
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
  } else if (event.name === "approval") {
    const { call, ...question } = event.data;
    ask(parts, call, question);
  } else if (event.name === "approved") {
    ask(parts, event.data.call, null);
  } else if (event.name === "tool_result") {
    const { id, output, files, is_error } = event.data;
    const { videos = [], model = "", sources = [] } = event.data;
    const failed = is_error;
    finish(parts, id, { output, files, videos, model, sources, failed });
  } else if (event.name === "media") {
    parts.push({ kind: "media", ...event.data });
  }
}

function ask(parts: Part[], id: string, question: Question | null): void {
  for (const part of parts) {
    if (part.kind === "tool" && part.id === id && part.output === null) {
      part.question = question;
      return;
    }
  }
}

/** Whether a tool waits for the user. */
export const isAsking = (parts: Part[]): boolean =>
  parts.some((part) => part.kind === "tool" && part.question !== null);

/** The arguments of a call as a person can read them. Code keeps its lines. */
export function readArguments(json: string): { name: string; text: string }[] {
  let value: unknown;
  try {
    value = JSON.parse(json);
  } catch {
    return [{ name: "", text: json }];
  }
  if (typeof value !== "object" || value === null || Array.isArray(value)) {
    return [{ name: "", text: json }];
  }
  return Object.entries(value).map(([name, argument]) => ({
    name,
    text:
      typeof argument === "string"
        ? argument
        : JSON.stringify(argument, null, 2),
  }));
}

/** After a stop, no more results come. */
export function cancelTools(parts: Part[]): void {
  for (const part of parts) {
    if (part.kind === "tool" && part.output === null) {
      part.output = "Cancelled.";
      part.failed = true;
      part.question = null;
    }
  }
}

/** The part of an answer that a user wants to copy. */
export function answerText(parts: Part[]): string {
  const texts = parts.filter((part) => part.kind === "text");
  return texts.map((part) => part.text).join("\n\n");
}
