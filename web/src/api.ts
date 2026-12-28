import { readEvents, type AnswerEvent, type Summary } from "./events";
import type { Item } from "./items";

/** An error answer of the server, with a code from `Failure` in auth.rs or `Problem` in chat.rs. */
export class ApiError extends Error {
  constructor(readonly code: string) {
    super(code);
  }
}

const texts: Record<string, string> = {
  unavailable: "This does not work right now. Try again later.",
  failed: "The single sign-on failed. Try again.",
  expired: "The login took too long. Try again.",
  "wrong-password": "The username or the password is wrong.",
  "too-many-attempts": "Too many failed logins. Try again in 15 minutes.",
  "no-role": "Your account has no access. Ask an admin for a role.",
  "name-taken":
    "llama-lb already has a user with your name and a password. Log in to llama-lb with that password and connect your account there.",
  "bad-name": "The name of your account cannot be used. Ask an admin.",
  disabled: "Your user is disabled. Ask an admin.",
  "key-disabled":
    "Your API key “llama-chat” is disabled in llama-lb. Enable it there, or ask an admin.",
  "not-found": "This does not exist any more.",
  "bad-request": "The server did not accept this input.",
  answering: "The model is still answering. Wait, or stop it first.",
  "model-not-found":
    "The model does not exist any more, or you may not use it. Choose another one.",
  "model-busy": "All models are busy. Try again shortly.",
  "model-failed": "The model could not answer.",
  "too-many-steps":
    "The model used its tools too often without an answer. Try again to let it go on.",
  stopped: "The server has stopped the answer.",
  // Not from the server.
  connection: "The connection broke off.",
  "not-logged-in": "Your session has ended. Log in again.",
};

export function explain(error: unknown): string {
  const code = error instanceof ApiError ? error.code : "";
  return texts[code] ?? "Something went wrong. Try again.";
}

interface Sent {
  method?: "POST" | "PATCH" | "DELETE";
  body?: unknown;
  signal?: AbortSignal;
}

async function request(path: string, sent: Sent = {}): Promise<Response> {
  const { method, body, signal } = sent;
  const headers: Record<string, string> = {};
  if (method) {
    // Other sites cannot send this, see `guard` in auth.rs.
    headers["X-Requested-With"] = "llama-chat";
  }
  if (body !== undefined) {
    headers["Content-Type"] = "application/json";
  }
  const response = await fetch(path, {
    method: method ?? "GET",
    headers,
    body: body === undefined ? null : JSON.stringify(body),
    signal: signal ?? null,
  });
  if (!response.ok) {
    const answer: unknown = await response.json().catch(() => null);
    const code =
      typeof answer === "object" && answer !== null && "error" in answer
        ? String(answer.error)
        : `HTTP ${response.status}`;
    throw new ApiError(code);
  }
  return response;
}

export interface Options {
  /** The text of the button for single sign-on. Without it, users log in with a password. */
  sso: string | null;
}

export interface User {
  username: string;
}

export async function getOptions(): Promise<Options> {
  return (await (await request("/auth/options")).json()) as Options;
}

/** The logged-in user, or null. */
export async function getUser(): Promise<User | null> {
  try {
    return (await (await request("/auth/me")).json()) as User;
  } catch (error) {
    if (isCode(error, "not-logged-in")) {
      return null;
    }
    throw error;
  }
}

/** The names of the models that write text. */
export async function getModels(): Promise<string[]> {
  const list = (await (await request("/api/models")).json()) as {
    data: { id: string; output_modalities?: string[] }[];
  };
  const models = list.data.filter(
    (model) => model.output_modalities?.includes("text") ?? true,
  );
  return models.map((model) => model.id);
}

export interface ToolServer {
  name: string;
  /** Without a connection, there are no tools. */
  online: boolean;
  tools: { name: string; title: string; description: string }[];
}

export async function getTools(): Promise<ToolServer[]> {
  const list = (await (await request("/api/tools")).json()) as {
    servers: ToolServer[];
  };
  return list.servers;
}

export const fileUrl = (id: string): string =>
  `/api/files/${encodeURIComponent(id)}`;

export async function login(username: string, password: string): Promise<void> {
  const body = { username, password };
  await request("/auth/login", { method: "POST", body });
}

export async function logout(): Promise<void> {
  await request("/auth/logout", { method: "POST" });
}

export interface Page {
  items: Summary[];
  /** Leads to the next page. */
  next: string | null;
}

export async function getConversations(after?: string): Promise<Page> {
  const query = after ? `?after=${encodeURIComponent(after)}` : "";
  const response = await request(`/api/conversations${query}`);
  return (await response.json()) as Page;
}

export async function createConversation(
  model: string,
  tools_off: string[],
): Promise<Summary> {
  const sent: Sent = { method: "POST", body: { model, tools_off } };
  return (await (await request("/api/conversations", sent)).json()) as Summary;
}

const at = (id: string): string =>
  `/api/conversations/${encodeURIComponent(id)}`;

export async function getConversation(
  id: string,
): Promise<Summary & { items: Item[] }> {
  return (await (await request(at(id))).json()) as Summary & { items: Item[] };
}

export async function changeConversation(
  id: string,
  body: { title?: string; model?: string; tools_off?: string[] },
): Promise<Summary> {
  const response = await request(at(id), { method: "PATCH", body });
  return (await response.json()) as Summary;
}

export async function deleteConversation(id: string): Promise<void> {
  await request(at(id), { method: "DELETE" });
}

/** What to answer: a new message, the last one, or the last one again in place of its answer. */
export type Question = { text: string } | { again: true } | object;

/** How long the server may need to save an answer that was stopped just before. */
const PATIENCE = [100, 200, 300, 500];

/** Resolves when the answer begins. */
export async function ask(
  id: string,
  body: Question,
  signal: AbortSignal,
): Promise<AsyncGenerator<AnswerEvent>> {
  const waits = [...PATIENCE];
  for (;;) {
    try {
      const sent: Sent = { method: "POST", body, signal };
      const response = await request(`${at(id)}/messages`, sent);
      if (!response.body) {
        throw new Error("the answer has no body");
      }
      return readEvents(response.body);
    } catch (error) {
      const wait = isCode(error, "answering") ? waits.shift() : undefined;
      if (wait === undefined) {
        throw error;
      }
      await new Promise((resolve) => setTimeout(resolve, wait));
      signal.throwIfAborted();
    }
  }
}

export function isCode(error: unknown, code: string): boolean {
  return error instanceof ApiError && error.code === code;
}
