import type { Made } from "./desktop";
import {
  readEvents,
  type AnswerEvent,
  type FileInfo,
  type Search,
  type Summary,
} from "./events";
import { fileUrl, type Item } from "./items";
import type { Model, Preferred } from "./models";
import type { Schedule } from "./schedule";

export { fileUrl };

/** An error answer of the server, with a code from `Failure` in auth.rs or `Problem` in chat.rs. */
export class ApiError extends Error {
  constructor(
    readonly code: string,
    /** From the engine. */
    readonly detail = "",
  ) {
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
  "not-admin": "Only admins can do this. If you are one, log in again.",
  "bad-request": "The server did not accept this input.",
  answering: "The model is still answering. Wait, or stop it first.",
  "model-not-found":
    "The model does not exist any more, or you may not use it. Choose another one.",
  "model-busy": "All models are busy. Try again shortly.",
  "model-failed": "The model could not answer.",
  "too-many-steps":
    "The model used its tools too often without an answer. Try again to let it go on.",
  stopped: "The server has stopped the answer.",
  "too-large":
    "This is too large. The files of a message can have 20 MB together.",
  "storage-full":
    "Your storage is full. Delete pictures of the editor, or conversations with pictures, videos or files, that you do not need any more.",
  "not-a-picture": "Only PNG, JPEG and WebP pictures can be used.",
  "unreadable-file": "This file cannot be used.",
  "too-many-files": "A message can have 4 files besides pictures.",
  // Of videos.
  cancelled: "The video was cancelled.",
  "video-lost": "The video was lost while it was being made. Try again.",
  "video-expired": "The file of the video was not available any more.",
  "video-too-large": "The video is too large to be stored.",
  // Not from the server.
  "too-many-notes": "There is no room for more notes. Delete some first.",
  "too-many-pictures": "A message can have 4 pictures.",
  connection: "The connection broke off.",
  "no-browser": "Your browser could not be opened.",
  "not-logged-in": "Your session has ended. Log in again.",
};

export function explain(error: unknown): string {
  if (!(error instanceof ApiError)) {
    return explainCode("");
  }
  const text = explainCode(error.code);
  return error.detail ? `${text} ${error.detail}` : text;
}

export function explainCode(code: string): string {
  return texts[code] ?? "Something went wrong. Try again.";
}

interface Sent {
  method?: "POST" | "PUT" | "PATCH" | "DELETE";
  /** Sent as JSON, unless it is a form or a file. */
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
  const isReady = body instanceof FormData || body instanceof Blob;
  // The browser writes the type of a form and of a file.
  if (body !== undefined && !isReady) {
    headers["Content-Type"] = "application/json";
  }
  const response = await fetch(path, {
    method: method ?? "GET",
    headers,
    body: body === undefined ? null : isReady ? body : JSON.stringify(body),
    signal: signal ?? null,
  });
  if (!response.ok) {
    const answer: unknown = await response.json().catch(() => null);
    const code =
      typeof answer === "object" && answer !== null && "error" in answer
        ? String(answer.error)
        : `HTTP ${response.status}`;
    const detail =
      typeof answer === "object" && answer !== null && "message" in answer
        ? String(answer.message)
        : "";
    throw new ApiError(code, detail);
  }
  return response;
}

export interface Options {
  /** The text of the button for single sign-on. Without it, users log in with a password. */
  sso: string | null;
}

export interface User {
  username: string;
  /** May write announcements and set the preferred models. */
  admin: boolean;
  /** Whether this server has a memory. */
  memory: boolean;
}

export async function getOptions(): Promise<Options> {
  return (await (await request("/auth/options")).json()) as Options;
}

/** What the models should know in every conversation. */
export interface Note {
  id: number;
  text: string;
  updated_at: number;
}

export interface Memory {
  /** Whether the user lets the models use it. */
  on: boolean;
  /** The oldest first. */
  notes: Note[];
}

const NOTES = "/api/memory/notes";

export async function getMemory(): Promise<Memory> {
  return (await (await request("/api/memory")).json()) as Memory;
}

export async function setMemory(on: boolean): Promise<void> {
  await request("/api/memory", { method: "PUT", body: { on } });
}

/** Without an id, it is a new one. */
export async function saveNote(id: number | null, text: string): Promise<void> {
  const isNew = id === null;
  const method = isNew ? "POST" : "PUT";
  await request(isNew ? NOTES : `${NOTES}/${id}`, { method, body: { text } });
}

/** Without an id, all of them. */
export async function deleteNote(id: number | null): Promise<void> {
  await request(id === null ? NOTES : `${NOTES}/${id}`, { method: "DELETE" });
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

export async function getModels(): Promise<Model[]> {
  const list = (await (await request("/api/models")).json()) as {
    data: Model[];
  };
  return list.data;
}

const PREFERRED_MODELS = "/api/admin/preferred-models";

/** Only for admins. */
export async function getPreferred(): Promise<Preferred> {
  return (await (await request(PREFERRED_MODELS)).json()) as Preferred;
}

export async function setPreferred(body: Preferred): Promise<void> {
  await request(PREFERRED_MODELS, { method: "PUT", body });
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

/** One of the user's own, see `list` in computers.rs. */
export interface Computer {
  id: number;
  name: string;
  /** None before it has connected. */
  seen_at: number | null;
  /** Those that are connected. They are online when their tools are known. */
  servers: { name: string; online: boolean }[];
  /** The names of the tools that run without asking. */
  allowed: string[];
}

export interface Computers {
  /** Whether the operator wants this. */
  enabled: boolean;
  /** All tools of the computers run without asking. */
  yolo: boolean;
  computers: Computer[];
}

const COMPUTERS = "/api/computers";

export async function getComputers(): Promise<Computers> {
  const found = (await (await request(COMPUTERS)).json()) as Partial<Computers>;
  return { enabled: false, yolo: false, computers: [], ...found };
}

export async function addPairingCode(): Promise<string> {
  const response = await request(`${COMPUTERS}/codes`, { method: "POST" });
  return ((await response.json()) as { code: string }).code;
}

export async function removeComputer(id: number): Promise<void> {
  await request(`${COMPUTERS}/${id}`, { method: "DELETE" });
}

/** Its tools ask again. */
export async function forgetAllowed(id: number): Promise<void> {
  await request(`${COMPUTERS}/${id}/allowed`, { method: "DELETE" });
}

export async function setYolo(on: boolean): Promise<void> {
  await request(`${COMPUTERS}/yolo`, { method: "PUT", body: { on } });
}

/** Less than the server waits. */
const SEARCH_MS = 15_000;

export type Decision = "once" | "always" | "deny";

export interface Skill {
  name: string;
  description: string;
  /** Whether the tools that it needs are there. */
  usable: boolean;
}

export async function getSkills(): Promise<Skill[]> {
  const list = (await (await request("/api/skills")).json()) as {
    skills: Skill[];
  };
  return list.skills;
}

/** See `Video` in db/videos.rs. */
export interface Video {
  id: string;
  model: string;
  status: "queued" | "running" | "done" | "failed";
  /** In percent, if the engine tells it. */
  progress: number | null;
  error: string | null;
  message: string | null;
  file: FileInfo | null;
}

const videoAt = (id: string): string => `/api/videos/${encodeURIComponent(id)}`;

export async function getVideo(id: string): Promise<Video> {
  return (await (await request(videoAt(id))).json()) as Video;
}

export async function cancelVideo(id: string): Promise<void> {
  await request(videoAt(id), { method: "DELETE" });
}

/** Takes the session that the browser of the user has begun for the desktop app. */
export async function fetchLogin(body: Made): Promise<void> {
  await request("/auth/app", { method: "POST", body });
}

export async function login(username: string, password: string): Promise<void> {
  const body = { username, password };
  await request("/auth/login", { method: "POST", body });
}

export async function logout(): Promise<void> {
  await request("/auth/logout", { method: "POST" });
}

/** What an admin writes, see `Draft` in db/announcements.rs. */
export interface Draft extends Schedule {
  /** Markdown. */
  text: string;
  kind: "info" | "warning";
}

export interface Announcement extends Draft {
  id: number;
  /** Another one after every change. */
  updated_at: number;
}

async function readAnnouncements(path: string): Promise<Announcement[]> {
  const list = (await (await request(path)).json()) as {
    items: Announcement[];
  };
  return list.items;
}

/** Those that are visible now and that the user has not closed. */
export const getAnnouncements = (): Promise<Announcement[]> =>
  readAnnouncements("/api/announcements");

export async function closeAnnouncement(seen: Announcement): Promise<void> {
  const body = { updated_at: seen.updated_at };
  const path = `/api/announcements/${seen.id}/close`;
  await request(path, { method: "POST", body });
}

const ALL_ANNOUNCEMENTS = "/api/admin/announcements";

/** Also those that are planned or over. Only for admins. */
export const getAllAnnouncements = (): Promise<Announcement[]> =>
  readAnnouncements(ALL_ANNOUNCEMENTS);

/** Without an id, it is a new one. */
export async function saveAnnouncement(
  id: number | null,
  body: Draft,
): Promise<void> {
  if (id === null) {
    await request(ALL_ANNOUNCEMENTS, { method: "POST", body });
  } else {
    await request(`${ALL_ANNOUNCEMENTS}/${id}`, { method: "PUT", body });
  }
}

export async function deleteAnnouncement(id: number): Promise<void> {
  await request(`${ALL_ANNOUNCEMENTS}/${id}`, { method: "DELETE" });
}

/** A picture of the editor. */
export interface PictureInfo {
  id: string;
  name: string;
  updated_at: number;
}

export interface Version {
  id: number;
  created_at: number;
  size: number;
}

const PICTURES = "/api/pictures";
const pictureAt = (id: string): string =>
  `${PICTURES}/${encodeURIComponent(id)}`;

/** The last changed first. */
export async function getPictures(): Promise<PictureInfo[]> {
  const list = (await (await request(PICTURES)).json()) as {
    items: PictureInfo[];
  };
  return list.items;
}

/** The oldest version comes first. */
export async function getPicture(
  id: string,
): Promise<PictureInfo & { versions: Version[] }> {
  const response = await request(pictureAt(id));
  return (await response.json()) as PictureInfo & { versions: Version[] };
}

export async function addPicture(
  name: string,
  body: Blob,
): Promise<PictureInfo> {
  const path = `${PICTURES}?name=${encodeURIComponent(name)}`;
  const response = await request(path, { method: "POST", body });
  return (await response.json()) as PictureInfo;
}

export async function renamePicture(
  id: string,
  name: string,
): Promise<PictureInfo> {
  const sent: Sent = { method: "PATCH", body: { name } };
  return (await (await request(pictureAt(id), sent)).json()) as PictureInfo;
}

export async function deletePicture(id: string): Promise<void> {
  await request(pictureAt(id), { method: "DELETE" });
}

export async function addVersion(id: string, body: Blob): Promise<Version> {
  const path = `${pictureAt(id)}/versions`;
  const response = await request(path, { method: "POST", body });
  return (await response.json()) as Version;
}

export async function getVersion(id: string, version: number): Promise<Blob> {
  return (await request(`${pictureAt(id)}/versions/${version}`)).blob();
}

export async function deleteVersion(
  id: string,
  version: number,
): Promise<void> {
  const path = `${pictureAt(id)}/versions/${version}`;
  await request(path, { method: "DELETE" });
}

/** What a name is made from, see `From` in pictures/naming.rs. The preview is base64. */
export type NameSource = { description: string } | { preview: string };

/** Lets a chat model find a name. One that the user gives in the meantime stays. */
export async function namePicture(
  id: string,
  model: string,
  source: NameSource,
): Promise<PictureInfo> {
  const sent: Sent = { method: "POST", body: { model, ...source } };
  const response = await request(`${pictureAt(id)}/name`, sent);
  return (await response.json()) as PictureInfo;
}

/** What a model shall make for the editor, see `Wanted` in pictures/generate.rs. */
export interface Wanted {
  model: string;
  prompt: string;
  size?: string;
}

/** Makes a picture, or changes the given one. What is transparent in the mask may change. */
export async function generate(
  order: Wanted,
  picture: Blob | null,
  mask: Blob | null,
  signal: AbortSignal,
): Promise<Blob> {
  const body = new FormData();
  body.append("order", JSON.stringify(order));
  if (picture) {
    body.append("picture", picture);
  }
  if (mask) {
    body.append("mask", mask);
  }
  const sent: Sent = { method: "POST", body, signal };
  const response = await request(`${PICTURES}/generate`, sent);
  if (response.body) {
    const parts: Uint8Array<ArrayBuffer>[] = [];
    for await (const { name, data } of readEvents(response.body)) {
      if (name === "part") {
        parts.push(Uint8Array.from(atob(data.content), (c) => c.charCodeAt(0)));
      } else if (name === "picture") {
        return new Blob(parts, { type: data.mime });
      } else if (name === "error") {
        throw new ApiError(data.error, data.message);
      }
    }
  }
  throw new ApiError("connection");
}

/** The content of a file of a conversation. */
export async function getFile(id: string): Promise<Blob> {
  return (await request(fileUrl(id))).blob();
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
  body: Pick<
    Summary,
    "model" | "effort" | "image_model" | "video_model" | "tools_off" | "skills"
  >,
): Promise<Summary> {
  const sent: Sent = { method: "POST", body };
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
  body: {
    title?: string;
    model?: string;
    effort?: string;
    image_model?: string;
    video_model?: string;
    tools_off?: string[];
    skills?: string[];
  },
): Promise<Summary> {
  const response = await request(at(id), { method: "PATCH", body });
  return (await response.json()) as Summary;
}

/** Lets the model find a title. One that the user has chosen stays. */
export async function nameConversation(id: string): Promise<Summary> {
  const response = await request(`${at(id)}/name`, { method: "POST" });
  return (await response.json()) as Summary;
}

/** Answers a tool that asks whether it may run. */
export async function decide(
  id: string,
  question: string,
  decision: Decision,
): Promise<void> {
  const path = `${at(id)}/approvals/${encodeURIComponent(question)}`;
  await request(path, { method: "POST", body: { decision } });
}

/** Makes a search for the server, which goes on without it if it fails. */
export async function search(id: string, asked: Search): Promise<void> {
  let answer = { status: 0, text: "" };
  try {
    const response = await fetch(asked.url, {
      method: "POST",
      headers: {
        "Content-Type": "application/json",
        Accept: "application/json, text/event-stream",
      },
      body: JSON.stringify(asked.body),
      credentials: "omit",
      signal: AbortSignal.timeout(SEARCH_MS),
    });
    answer = { status: response.status, text: await response.text() };
  } catch {
    // Offline, blocked or too slow.
  }
  const path = `${at(id)}/searches/${encodeURIComponent(asked.id)}`;
  await request(path, { method: "POST", body: answer });
}

export async function deleteConversation(id: string): Promise<void> {
  await request(at(id), { method: "DELETE" });
}

/** What to answer: a new message, the last one, or the last one again in place of its answer. */
export type Question = NewMessage | { again: true } | Record<string, never>;

export interface NewMessage {
  text: string;
  /** The ids of pictures that the server has already. */
  pictures: string[];
  files: File[];
}

/** Files make a message a form. */
function toBody(question: Question): unknown {
  if (!("files" in question)) {
    return question;
  }
  const { files, ...message } = question;
  if (files.length === 0) {
    return message;
  }
  const form = new FormData();
  form.append("message", JSON.stringify(message));
  for (const file of files) {
    form.append("file", file);
  }
  return form;
}

/** How long the server may need to save an answer that was stopped just before. */
const PATIENCE = [100, 200, 300, 500];

/** Resolves when the answer begins. */
export async function ask(
  id: string,
  question: Question,
  signal: AbortSignal,
): Promise<AsyncGenerator<AnswerEvent>> {
  const waits = [...PATIENCE];
  for (;;) {
    try {
      const body = toBody(question);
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
