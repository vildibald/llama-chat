import { SvelteMap } from "svelte/reactivity";

import * as api from "./api";
import type { AnswerEvent, FileInfo, Summary } from "./events";
import { addEvent, cancelTools, shown, toEntries, type Entry } from "./items";
import {
  MAX_PICTURES,
  modelsFor,
  obstacle,
  toOrder,
  type Choice,
  type Mode,
  type Model,
} from "./models";
import { prepare, release, type Attachment } from "./pictures";
import { route } from "./route.svelte";

const LAST_MODEL = "llama-chat-model";
const LAST_CHOICE = "llama-chat-media";

export interface Problem {
  text: string;
  /** From the engine. */
  detail: string;
}

const isAnswer = (kind: string | undefined): boolean =>
  kind === "text" || kind === "media";

/** One conversation with its messages. */
export class Chat {
  /** Null until the first message. */
  id = $state<string | null>(null);
  title = $state("");
  model = $state("");
  /** The names of the servers and tools that are switched off. */
  toolsOff = $state<string[]>([]);
  /** The names of the skills that are always loaded. */
  pinned = $state<string[]>([]);
  entries = $state<Entry[]>([]);
  loading = $state(false);
  answering = $state(false);
  /** The last answer ended at the limit for its length. */
  cutOff = $state(false);
  problem = $state<Problem | null>(null);
  /** What the user is writing. */
  draft = $state("");
  /** The pictures for the next message. */
  attachments = $state.raw<Attachment[]>([]);
  mode = $state<Mode>("chat");

  #controller: AbortController | null = null;
  /** Whether it worked, while a skill is being switched on or off. */
  #pinning: Promise<boolean> | null = null;
  readonly #chats: Chats;

  constructor(chats: Chats) {
    this.#chats = chats;
  }

  async load(id: string): Promise<void> {
    this.id = id;
    this.loading = true;
    try {
      const { title, model, tools_off, skills, items } =
        await api.getConversation(id);
      this.title = title;
      this.model = model;
      this.toolsOff = tools_off;
      this.pinned = skills;
      this.entries = toEntries(items);
      this.problem = null;
    } catch (error) {
      this.fail(error);
    } finally {
      this.loading = false;
    }
  }

  async send(): Promise<void> {
    if (!this.canSend) {
      return;
    }
    const text = this.draft.trim();
    const { mode, attachments } = this;
    this.draft = "";
    this.attachments = [];
    const before = this.entries.length;
    const pictures = attachments.map(({ url, name, stored }) =>
      stored ? shown(stored) : { url, name },
    );
    const makes = mode === "chat" ? {} : { makes: mode };
    this.entries.push({ role: "user", text, pictures, ...makes });
    const question: api.NewMessage = {
      text,
      pictures: attachments.flatMap(({ stored }) => stored?.id ?? []),
      files: attachments.flatMap(({ file }) => file ?? []),
    };
    if (mode !== "chat") {
      question.media = toOrder(mode, this.#chats.choices[mode]);
    }
    const isSent = await this.#answer(question);
    if (!isSent) {
      this.entries.splice(before);
      // The user may have begun to write something else.
      this.draft ||= text;
      if (this.attachments.length === 0) {
        this.attachments = attachments;
      }
    }
  }

  /** The model for the next message. */
  get currentModel(): string {
    return this.mode === "chat"
      ? this.model
      : this.#chats.choices[this.mode].model;
  }

  /** Why the message cannot be sent, if the user has to know. */
  get obstacle(): string {
    const { mode, currentModel, draft, attachments } = this;
    const models = this.#chats.models;
    const text = draft.trim();
    return obstacle(models, mode, currentModel, text, attachments.length);
  }

  get canSend(): boolean {
    const hasText = this.draft.trim() !== "";
    const isEnough =
      hasText || (this.attachments.length > 0 && this.mode !== "video");
    return (
      isEnough &&
      !this.answering &&
      this.currentModel !== "" &&
      this.obstacle === ""
    );
  }

  /** Adds pictures from the computer. */
  async attach(files: Iterable<File>): Promise<void> {
    this.problem = null;
    for (const file of files) {
      try {
        this.#add(await prepare(file));
      } catch (error) {
        this.fail(error);
      }
    }
  }

  /** Adds a picture of the conversation. */
  use(file: FileInfo): void {
    if (this.attachments.every((known) => known.stored?.id !== file.id)) {
      const { url, name } = shown(file);
      try {
        this.#add({ url, name, stored: file });
      } catch (error) {
        this.fail(error);
      }
    }
  }

  #add(attachment: Attachment): void {
    if (this.attachments.length === MAX_PICTURES) {
      release(attachment);
      throw new api.ApiError("too-many-pictures");
    }
    this.attachments = [...this.attachments, attachment];
  }

  detach(index: number): void {
    const removed = this.attachments[index];
    if (removed) {
      release(removed);
    }
    this.attachments = this.attachments.filter((_, at) => at !== index);
  }

  /** Replaces the last answer. */
  async again(): Promise<void> {
    const last = this.entries.at(-1);
    if (this.answering || !last) {
      return;
    }
    if (last.role === "assistant") {
      this.entries.pop();
    }
    if (!(await this.#answer({ again: true })) && last.role === "assistant") {
      this.entries.push(last);
    }
  }

  /** After an error: goes on after the last tool, or begins again. */
  async retry(): Promise<void> {
    if (this.id === null || this.answering) {
      return;
    }
    // After a lost connection, the server knows better what there is.
    await this.load(this.id);
    if (this.problem) {
      return;
    }
    const last = this.entries.at(-1);
    if (last?.role === "assistant" && isAnswer(last.parts.at(-1)?.kind)) {
      await this.again();
    } else {
      await this.#answer({});
    }
  }

  stop(): void {
    this.#controller?.abort();
  }

  async setModel(model: string): Promise<void> {
    const before = this.model;
    this.model = model;
    localStorage.setItem(LAST_MODEL, model);
    if (this.id === null) {
      return;
    }
    try {
      this.#chats.update(await api.changeConversation(this.id, { model }));
    } catch (error) {
      this.model = before;
      this.fail(error);
    }
  }

  /** Switches a server or a tool on or off, from the next message on. */
  async switchTool(name: string, on: boolean): Promise<void> {
    const before = this.toolsOff;
    const others = before.filter((other) => other !== name);
    const after = on ? others : [...others, name];
    this.toolsOff = after;
    if (this.id === null) {
      return;
    }
    try {
      await api.changeConversation(this.id, { tools_off: after });
    } catch (error) {
      this.toolsOff = before;
      this.fail(error);
    }
  }

  /** Loads a skill always or only when the model wants it, from the next message on. */
  async pin(name: string, on: boolean): Promise<void> {
    const before = this.pinned;
    const others = before.filter((other) => other !== name);
    const after = on ? [...others, name] : others;
    this.pinned = after;
    if (this.id === null) {
      return;
    }
    const pinning = this.#savePins(this.id, before, after);
    this.#pinning = pinning;
    await pinning;
    if (this.#pinning === pinning) {
      this.#pinning = null;
    }
  }

  async #savePins(
    id: string,
    before: string[],
    skills: string[],
  ): Promise<boolean> {
    try {
      await api.changeConversation(id, { skills });
      return true;
    } catch (error) {
      this.pinned = before;
      this.fail(error);
      return false;
    }
  }

  fail(error: unknown): void {
    this.problem = { text: api.explain(error), detail: "" };
    this.#chats.checkSession(error);
  }

  /** False if the server did not take the question. */
  async #answer(question: api.Question): Promise<boolean> {
    const controller = new AbortController();
    this.#controller = controller;
    this.answering = true;
    this.cutOff = false;
    this.problem = null;
    let isSent = false;
    try {
      const id = this.id ?? (await this.#create());
      this.#chats.running.set(id, this);
      // The skill is for this message already.
      if ((await this.#pinning) === false) {
        return false;
      }
      const events = await api.ask(id, question, controller.signal);
      isSent = true;
      await this.#receive(events);
    } catch (error) {
      if (controller.signal.aborted) {
        // The server may have the message already.
        isSent = true;
      } else {
        this.fail(isSent ? new api.ApiError("connection") : error);
      }
    } finally {
      const last = this.entries.at(-1);
      if (last?.role === "assistant") {
        cancelTools(last.parts);
        if (last.parts.length === 0) {
          // Stopped before anything came, which is the same as no answer.
          this.entries.pop();
        }
      }
      this.answering = false;
      if (this.id !== null) {
        this.#chats.running.delete(this.id);
      }
    }
    return isSent;
  }

  async #create(): Promise<string> {
    // Someone may have only models for pictures.
    const model = this.model || this.currentModel;
    const created = await api.createConversation(
      model,
      this.toolsOff,
      this.pinned,
    );
    this.id = created.id;
    this.#chats.created(this, created);
    return created.id;
  }

  async #receive(events: AsyncGenerator<AnswerEvent>): Promise<void> {
    if (this.title === "") {
      // The server makes nearly the same, but tells it only at the end.
      const first = this.entries[0];
      this.title =
        first?.role === "user"
          ? (first.text.split("\n")[0] ?? "") || "Picture"
          : "";
    }
    this.#chats.active(this);
    if (this.entries.at(-1)?.role !== "assistant") {
      this.entries.push({ role: "assistant", parts: [] });
    }
    for await (const event of events) {
      if (event.name === "done") {
        this.title = event.data.conversation.title;
        this.cutOff = event.data.cut_off;
        this.#chats.update(event.data.conversation);
        return;
      }
      if (event.name === "error") {
        this.fail(new api.ApiError(event.data.error));
        if (this.problem) {
          this.problem.detail = event.data.message ?? "";
        }
        return;
      }
      if (event.name === "question") {
        this.#stored(event.data.files);
        continue;
      }
      const last = this.entries.at(-1);
      if (last?.role === "assistant") {
        addEvent(last.parts, event);
      }
    }
    throw new Error("the answer has no end");
  }

  /** The server has the pictures of the last message now, so the previews are not needed. */
  #stored(files: FileInfo[]): void {
    const asked = this.entries.findLast((entry) => entry.role === "user");
    if (asked?.role === "user") {
      for (const picture of asked.pictures) {
        if (picture.url.startsWith("blob:")) {
          URL.revokeObjectURL(picture.url);
        }
      }
      asked.pictures = files.map(shown);
    }
  }
}

function lastChoices(): Record<"image" | "video", Choice> {
  const none = { model: "", size: "", amount: "" };
  const last = JSON.parse(localStorage.getItem(LAST_CHOICE) ?? "{}") as Partial<
    Record<"image" | "video", Choice>
  >;
  return {
    image: { ...none, ...last.image },
    video: { ...none, ...last.video },
  };
}

/** Everything behind the login. */
export class Chats {
  list = $state<Summary[]>([]);
  next = $state<string | null>(null);
  models = $state.raw<Model[]>([]);
  /** What the user has last chosen for pictures and videos. */
  choices = $state<Record<"image" | "video", Choice>>(lastChoices());
  /** The servers with tools, without a connection as well. */
  servers = $state<api.ToolServer[]>([]);
  skills = $state.raw<api.Skill[]>([]);
  open = $state<Chat>(new Chat(this));
  /** Why the list or the models are missing. */
  problem = $state("");
  /** The conversations that are being answered, also those that are not open. */
  readonly running = new SvelteMap<string, Chat>();

  readonly #onlogout: (error: unknown) => void;

  constructor(onlogout: (error: unknown) => void) {
    this.#onlogout = onlogout;
  }

  async load(): Promise<void> {
    try {
      const [models, page, servers, skills] = await Promise.all([
        api.getModels(),
        api.getConversations(),
        api.getTools(),
        api.getSkills(),
      ]);
      this.servers = servers;
      this.skills = skills;
      this.models = models;
      this.#checkChoices();
      this.list = page.items;
      this.next = page.next;
      if (!this.open.model && this.open.id === null) {
        this.open.model = this.#usualModel();
      }
    } catch (error) {
      this.#report(error);
    }
  }

  /** Servers come and go. */
  async loadTools(): Promise<void> {
    try {
      this.servers = await api.getTools();
    } catch (error) {
      this.#report(error);
    }
  }

  /** What a skill needs comes and goes with the servers. */
  async loadSkills(): Promise<void> {
    try {
      this.skills = await api.getSkills();
    } catch (error) {
      this.#report(error);
    }
  }

  async more(): Promise<void> {
    if (this.next === null) {
      return;
    }
    try {
      const page = await api.getConversations(this.next);
      const known = new Set(this.list.map((chat) => chat.id));
      this.list.push(...page.items.filter((chat) => !known.has(chat.id)));
      this.next = page.next;
    } catch (error) {
      this.#report(error);
    }
  }

  /** Opens the conversation of the address, or a new one. */
  show(path: string): void {
    const id = /^\/c\/(\w+)$/.exec(path)?.[1] ?? null;
    if (id !== null && id === this.open.id) {
      return;
    }
    const running = id === null ? undefined : this.running.get(id);
    this.open = running ?? new Chat(this);
    if (id === null) {
      this.open.model = this.#usualModel();
    } else if (!running) {
      void this.open.load(id);
    }
  }

  go(id: string | null): void {
    route.go(id === null ? "/" : `/c/${id}`);
    this.show(route.path);
  }

  /** The address of the open conversation. */
  get path(): string {
    return this.open.id === null ? "/" : `/c/${this.open.id}`;
  }

  async rename(id: string, title: string): Promise<void> {
    try {
      this.update(await api.changeConversation(id, { title }));
    } catch (error) {
      this.#report(error);
    }
  }

  async remove(id: string): Promise<void> {
    this.running.get(id)?.stop();
    try {
      await api.deleteConversation(id);
    } catch (error) {
      if (!api.isCode(error, "not-found")) {
        this.#report(error);
        return;
      }
    }
    this.list = this.list.filter((chat) => chat.id !== id);
    if (this.open.id === id) {
      if (route.isEditor) {
        this.show("/");
        return;
      }
      this.go(null);
    }
  }

  stopAll(): void {
    for (const chat of this.running.values()) {
      chat.stop();
    }
  }

  created(chat: Chat, summary: Summary): void {
    this.list.unshift(summary);
    if (this.open === chat && !route.isEditor) {
      route.replace(`/c/${summary.id}`);
    }
  }

  /** A message moves its conversation to the top. */
  active(chat: Chat): void {
    const found = this.list.find((entry) => entry.id === chat.id);
    if (found) {
      found.title = chat.title;
      this.list = [found, ...this.list.filter((entry) => entry !== found)];
    }
  }

  update(summary: Summary): void {
    const found = this.list.find((entry) => entry.id === summary.id);
    if (found) {
      Object.assign(found, summary);
    }
    if (this.open.id === summary.id) {
      this.open.title = summary.title;
    }
  }

  checkSession(error: unknown): void {
    if (api.isCode(error, "not-logged-in")) {
      this.stopAll();
      this.#onlogout(error);
    }
  }

  #report(error: unknown): void {
    this.problem = api.explain(error);
    this.checkSession(error);
  }

  #usualModel(): string {
    const last = localStorage.getItem(LAST_MODEL) ?? "";
    const names = modelsFor(this.models, "chat");
    return names.includes(last) ? last : (names[0] ?? "");
  }

  /** Models can be gone since the last visit. */
  #checkChoices(): void {
    for (const kind of ["image", "video"] as const) {
      const names = modelsFor(this.models, kind);
      if (!names.includes(this.choices[kind].model)) {
        this.choices[kind].model = names[0] ?? "";
      }
    }
  }

  choose(kind: "image" | "video", change: Partial<Choice>): void {
    Object.assign(this.choices[kind], change);
    localStorage.setItem(LAST_CHOICE, JSON.stringify(this.choices));
  }
}
