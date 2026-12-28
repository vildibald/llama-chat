import { SvelteMap } from "svelte/reactivity";

import * as api from "./api";
import type { AnswerEvent, Summary } from "./events";
import { addEvent, cancelTools, toEntries, type Entry } from "./items";

const LAST_MODEL = "llama-chat-model";

export interface Problem {
  text: string;
  /** From the engine. */
  detail: string;
}

/** One conversation with its messages. */
export class Chat {
  /** Null until the first message. */
  id = $state<string | null>(null);
  title = $state("");
  model = $state("");
  /** The names of the servers and tools that are switched off. */
  toolsOff = $state<string[]>([]);
  entries = $state<Entry[]>([]);
  loading = $state(false);
  answering = $state(false);
  /** The last answer ended at the limit for its length. */
  cutOff = $state(false);
  problem = $state<Problem | null>(null);
  /** What the user is writing. */
  draft = $state("");

  #controller: AbortController | null = null;
  readonly #chats: Chats;

  constructor(chats: Chats) {
    this.#chats = chats;
  }

  async load(id: string): Promise<void> {
    this.id = id;
    this.loading = true;
    try {
      const { title, model, tools_off, items } = await api.getConversation(id);
      this.title = title;
      this.model = model;
      this.toolsOff = tools_off;
      this.entries = toEntries(items);
      this.problem = null;
    } catch (error) {
      this.fail(error);
    } finally {
      this.loading = false;
    }
  }

  async send(): Promise<void> {
    const text = this.draft.trim();
    if (!text || this.answering) {
      return;
    }
    this.draft = "";
    const before = this.entries.length;
    this.entries.push({ role: "user", text });
    const isSent = await this.#answer({ text });
    if (!isSent) {
      this.entries.splice(before);
      // The user may have begun to write something else.
      this.draft ||= text;
    }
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
    if (last?.role === "assistant" && last.parts.at(-1)?.kind === "text") {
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
      }
      this.answering = false;
      if (this.id !== null) {
        this.#chats.running.delete(this.id);
      }
    }
    return isSent;
  }

  async #create(): Promise<string> {
    const created = await api.createConversation(this.model, this.toolsOff);
    this.id = created.id;
    this.#chats.created(this, created);
    return created.id;
  }

  async #receive(events: AsyncGenerator<AnswerEvent>): Promise<void> {
    if (this.title === "") {
      // The server makes nearly the same, but tells it only at the end.
      const first = this.entries[0];
      this.title =
        first?.role === "user" ? (first.text.split("\n")[0] ?? "") : "";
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
      const last = this.entries.at(-1);
      if (last?.role === "assistant") {
        addEvent(last.parts, event);
      }
    }
    throw new Error("the answer has no end");
  }
}

/** Everything behind the login. */
export class Chats {
  list = $state<Summary[]>([]);
  next = $state<string | null>(null);
  models = $state<string[]>([]);
  /** The servers with tools, without a connection as well. */
  servers = $state<api.ToolServer[]>([]);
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
      const [models, page, servers] = await Promise.all([
        api.getModels(),
        api.getConversations(),
        api.getTools(),
      ]);
      this.servers = servers;
      this.models = models;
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
    history.pushState(null, "", id === null ? "/" : `/c/${id}`);
    this.show(location.pathname);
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
    if (this.open === chat) {
      history.replaceState(null, "", `/c/${summary.id}`);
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
    return this.models.includes(last) ? last : (this.models[0] ?? "");
  }
}
