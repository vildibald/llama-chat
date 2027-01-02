/** What a tool returned besides text. */
export interface FileInfo {
  id: string;
  name: string;
  mime: string;
  size: number;
  /** The length of its text, only of documents that the user has attached. */
  chars?: number;
}

/** A web page that a tool has used. */
export interface Source {
  title: string;
  url: string;
}

/** A tool on a computer of the user asks whether it may run. */
export interface Question {
  id: string;
  computer: string;
  /** Its name there. */
  tool: string;
  /** Whether "once" is for all its calls in this answer. */
  whole_answer?: boolean;
}

/** What the page asks a search service for the server. */
export interface Search {
  id: string;
  url: string;
  body: unknown;
}

/** The events of an answer, see docs/chat.md. */
export type AnswerEvent =
  | { name: "text" | "reasoning"; data: { delta: string } }
  | { name: "tool_call"; data: { id: string; name: string; arguments: string } }
  /** The tool asks whether it may run. */
  | { name: "approval"; data: Question & { call: string } }
  | { name: "approved"; data: { call: string } }
  | { name: "search"; data: Search }
  | {
      name: "tool_result";
      data: {
        id: string;
        output: string;
        files: FileInfo[];
        /** The ids of videos that are being made. */
        videos?: string[];
        /** The one that made the files or videos. */
        model?: string;
        sources?: Source[];
        is_error: boolean;
      };
    }
  /** The files that came with the message, as the server has stored them. */
  | { name: "question"; data: { files: FileInfo[] } }
  /** For the editor: base64 that has to be joined, and then its type. */
  | { name: "part"; data: { content: string } }
  | { name: "picture"; data: { mime: string } }
  /** From a model for pictures or videos. */
  | { name: "media"; data: { files: FileInfo[]; videos: string[] } }
  | { name: "done"; data: { conversation: Summary; cut_off: boolean } }
  | { name: "error"; data: { error: string; message?: string } };

/** A conversation without its items. */
export interface Summary {
  id: string;
  /** Empty before the first message. */
  title: string;
  model: string;
  /** How much it should think. Empty: the default of the model. */
  effort: string;
  /** The one for the tools for pictures. Empty: the chat model chooses. */
  image_model: string;
  /** The same for videos. */
  video_model: string;
  /** The names of the servers and tools that the user has switched off. */
  tools_off: string[];
  /** The skills that are pinned. */
  skills: string[];
  created_at: number;
  updated_at: number;
}

/** Reads the events of a response. `EventSource` cannot send a POST. */
export async function* readEvents(
  body: ReadableStream<Uint8Array<ArrayBuffer>>,
): AsyncGenerator<AnswerEvent> {
  const reader = body.pipeThrough(new TextDecoderStream()).getReader();
  let buffer = "";
  try {
    for (;;) {
      const { done, value } = await reader.read();
      if (done) {
        return;
      }
      buffer += value;
      const events = buffer.split("\n\n");
      buffer = events.pop() ?? "";
      for (const event of events) {
        const parsed = parse(event);
        if (parsed) {
          yield parsed;
        }
      }
    }
  } finally {
    // Also when the loop over the events ends early.
    await reader.cancel().catch(() => undefined);
  }
}

/** Null for a comment, which only keeps the connection open. */
function parse(event: string): AnswerEvent | null {
  let name = "";
  let data = "";
  for (const line of event.split("\n")) {
    if (line.startsWith("event: ")) {
      name = line.slice(7);
    } else if (line.startsWith("data: ")) {
      data += line.slice(6);
    }
  }
  return data ? ({ name, data: JSON.parse(data) } as AnswerEvent) : null;
}
