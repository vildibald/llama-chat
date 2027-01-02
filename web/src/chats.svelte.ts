import { SvelteMap } from "svelte/reactivity";

import * as api from "./api";
import { showWindow } from "./desktop";
import type { AnswerEvent, FileInfo, Summary } from "./events";
import {
  addEvent,
  cancelTools,
  isAsking,
  shown,
  sortOut,
  toEntries,
  type Entry,
  type Makes,
} from "./items";
import {
  chatModels,
  imageModels,
  MAX_DOCUMENTS,
  MAX_PICTURES,
  MAX_UPLOAD,
  namer,
  obstacle,
  videoModels,
  type Choice,
  type Model,
} from "./models";
import { prepare, release, type Attachment } from "./pictures";
import { route } from "./route.svelte";

const LAST_MODEL = "llama-chat-model";
const LAST_EFFORT = "llama-chat-effort";
const LAST_TOOL_MODEL: Record<Makes, string> = {
  image: "llama-chat-image-model",
  video: "llama-chat-video-model",
};
/** After how many answers a conversation still can get its title, if the model was busy before. */
const MAX_TITLE_TRIES = 3;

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
  /** How much it should think. Empty, or unknown to the model: its default. */
  effort = $state("");
  /** Those for the tools for pictures and videos. Empty: the chat model chooses. */
  toolModels = $state<Record<Makes, string>>({ image: "", video: "" });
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
  /** The pictures and documents for the next message. */
  attachments = $state.raw<Attachment[]>([]);
  /** How many more pictures are being made ready. */
  preparing = $state(0);
  /** The message goes out as soon as its pictures are ready. */
  waiting = $state(false);

  #controller: AbortController | null = null;
  /** Whether all pictures could be attached, once they are ready. */
  #attaching: Promise<boolean> = Promise.resolve(true);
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
      const { title, model, effort, tools_off, skills, items, ...models } =
        await api.getConversation(id);
      this.title = title;
      this.model = model;
      this.effort = effort;
      this.toolModels = {
        image: models.image_model,
        video: models.video_model,
      };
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
    if (!this.canSend || !(await this.#hasPictures()) || !this.canSend) {
      return;
    }
    const text = this.draft.trim();
    const { attachments } = this;
    this.draft = "";
    this.attachments = [];
    const before = this.entries.length;
    const pictures = attachments
      .filter(({ isDocument }) => !isDocument)
      .map(({ url, name, stored }) => (stored ? shown(stored) : { url, name }));
    const documents = attachments
      .filter(({ isDocument }) => isDocument)
      .map(({ name, file }) => ({ name, mime: "", size: file?.size ?? 0 }));
    this.entries.push({ role: "user", text, pictures, documents });
    const question: api.NewMessage = {
      text,
      pictures: attachments.flatMap(({ stored }) => stored?.id ?? []),
      files: attachments.flatMap(({ file }) => file ?? []),
    };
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

  /** Waits for the pictures of the message. False if one is missing, which the user sees. */
  async #hasPictures(): Promise<boolean> {
    let isComplete = true;
    this.waiting = this.preparing > 0;
    while (this.preparing > 0) {
      isComplete = (await this.#attaching) && isComplete;
    }
    this.waiting = false;
    return isComplete;
  }

  /** Why the message cannot be sent, if the user has to know. */
  get obstacle(): string {
    const { models } = this.#chats;
    const documents = this.#documents.length;
    if (documents > 0) {
      return "";
    }
    const pictures = this.attachments.length + this.preparing;
    return obstacle(models, this.model, this.draft.trim(), pictures);
  }

  get #documents(): Attachment[] {
    return this.attachments.filter(({ isDocument }) => isDocument);
  }

  get canSend(): boolean {
    const hasText = this.draft.trim() !== "";
    const hasFiles = this.attachments.length + this.preparing > 0;
    const isFree = !this.answering && !this.waiting;
    return (
      (hasText || hasFiles) &&
      isFree &&
      this.model !== "" &&
      this.obstacle === ""
    );
  }

  /** Adds files from the computer. */
  async attach(files: File[]): Promise<void> {
    this.problem = null;
    const before = this.preparing > 0 ? this.#attaching : true;
    this.preparing += files.length;
    const added = this.#prepare(files);
    this.#attaching = Promise.all([before, added]).then((all) =>
      all.every(Boolean),
    );
    await added;
  }

  /** False if one of them cannot be used. */
  async #prepare(files: File[]): Promise<boolean> {
    let isComplete = true;
    for (const file of files) {
      try {
        this.#add(await prepare(file));
      } catch (error) {
        isComplete = false;
        this.fail(error);
      } finally {
        this.preparing -= 1;
      }
    }
    return isComplete;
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
    const documents = this.#documents.length;
    const pictures = this.attachments.length - documents;
    const size = [...this.attachments, attachment]
      .map(({ file }) => file?.size ?? 0)
      .reduce((sum, size) => sum + size);
    const problem =
      attachment.isDocument && documents === MAX_DOCUMENTS
        ? "too-many-files"
        : !attachment.isDocument && pictures === MAX_PICTURES
          ? "too-many-pictures"
          : size > MAX_UPLOAD
            ? "too-large"
            : "";
    if (problem) {
      release(attachment);
      throw new api.ApiError(problem);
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

  /** Chooses how much the model thinks, from the next message on. */
  async setEffort(effort: string): Promise<void> {
    const before = this.effort;
    this.effort = effort;
    localStorage.setItem(LAST_EFFORT, effort);
    if (this.id === null) {
      return;
    }
    try {
      await api.changeConversation(this.id, { effort });
    } catch (error) {
      this.effort = before;
      this.fail(error);
    }
  }

  /** Chooses the model for the tools for pictures or videos, from the next message on. */
  async setToolModel(kind: Makes, name: string): Promise<void> {
    const before = this.toolModels[kind];
    this.toolModels[kind] = name;
    localStorage.setItem(LAST_TOOL_MODEL[kind], name);
    if (this.id === null) {
      return;
    }
    try {
      await api.changeConversation(this.id, { [`${kind}_model`]: name });
    } catch (error) {
      this.toolModels[kind] = before;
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

  /** Whether a tool waits for the user. */
  get asking(): boolean {
    const last = this.entries.at(-1);
    return last?.role === "assistant" && isAsking(last.parts);
  }

  /** Answers a tool that asks. False if that did not work. */
  async decide(question: string, decision: api.Decision): Promise<boolean> {
    if (this.id === null) {
      return false;
    }
    try {
      await api.decide(this.id, question, decision);
      return true;
    } catch (error) {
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
    const created = await api.createConversation({
      model: this.model,
      effort: this.effort,
      image_model: this.toolModels.image,
      video_model: this.toolModels.video,
      tools_off: this.toolsOff,
      skills: this.pinned,
    });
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
          ? (first.text.split("\n")[0] ?? "") ||
            (first.documents[0]?.name ?? "Picture")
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
        void this.#findTitle();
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
      if (event.name === "search" && this.id !== null) {
        // The answer may have been stopped in the meantime.
        void api.search(this.id, event.data).catch(() => undefined);
        continue;
      }
      if (event.name === "approval") {
        void showWindow();
      }
      const last = this.entries.at(-1);
      if (last?.role === "assistant") {
        addEvent(last.parts, event);
      }
    }
    throw new Error("the answer has no end");
  }

  /** The model gives the conversation a title. The answer does not wait for it. */
  async #findTitle(): Promise<void> {
    const questions = this.entries.filter(({ role }) => role === "user");
    if (this.id === null || questions.length > MAX_TITLE_TRIES) {
      return;
    }
    try {
      const { title } = await api.nameConversation(this.id);
      this.title = title;
      this.#chats.retitle(this.id, title);
    } catch {
      // Then it keeps the beginning of the first message.
    }
  }

  /** The server has the files of the last message now, so the previews are not needed. */
  #stored(files: FileInfo[]): void {
    const asked = this.entries.findLast((entry) => entry.role === "user");
    if (asked?.role === "user") {
      for (const picture of asked.pictures) {
        if (picture.url.startsWith("blob:")) {
          URL.revokeObjectURL(picture.url);
        }
      }
      Object.assign(asked, sortOut(files));
    }
  }
}

/** To see whether there are other tools now. */
const onlineServers = ({ computers }: api.Computers): string =>
  computers
    .flatMap(({ servers }) => servers)
    .filter(({ online }) => online)
    .map(({ name }) => name)
    .join();

/** Everything behind the login. */
export class Chats {
  list = $state<Summary[]>([]);
  next = $state<string | null>(null);
  models = $state.raw<Model[]>([]);
  /** The servers with tools, without a connection as well. */
  servers = $state<api.ToolServer[]>([]);
  skills = $state.raw<api.Skill[]>([]);
  computers = $state.raw<api.Computers>({
    enabled: false,
    yolo: false,
    computers: [],
  });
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
      const [models, page, servers, skills, computers] = await Promise.all([
        api.getModels(),
        api.getConversations(),
        api.getTools(),
        api.getSkills(),
        api.getComputers(),
      ]);
      this.computers = computers;
      this.servers = servers;
      this.skills = skills;
      this.models = models;
      this.list = page.items;
      this.next = page.next;
      if (!this.open.model && this.open.id === null) {
        this.open.model = this.#usualModel();
        this.open.effort = localStorage.getItem(LAST_EFFORT) ?? "";
        this.open.toolModels = this.#usualToolModels();
      }
    } catch (error) {
      this.#report(error);
    }
  }

  /** An admin has changed which ones are preferred. */
  async loadModels(): Promise<void> {
    try {
      this.models = await api.getModels();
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

  async loadComputers(): Promise<void> {
    const before = onlineServers(this.computers);
    try {
      this.computers = await api.getComputers();
      if (onlineServers(this.computers) !== before) {
        await this.loadTools();
      }
    } catch (error) {
      this.#report(error);
    }
  }

  /** Lets all tools of the user's computers run without asking, or not any more. */
  async setYolo(yolo: boolean): Promise<void> {
    const before = this.computers;
    this.computers = { ...before, yolo };
    try {
      await api.setYolo(yolo);
    } catch (error) {
      this.computers = before;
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
      this.open.effort = localStorage.getItem(LAST_EFFORT) ?? "";
      this.open.toolModels = this.#usualToolModels();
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

  retitle(id: string, title: string): void {
    const found = this.list.find((entry) => entry.id === id);
    if (found) {
      found.title = title;
    }
    if (this.open.id === id) {
      this.open.title = title;
    }
  }

  /** The model that finds names for pictures. */
  namer(hasToSee: boolean): string | undefined {
    return namer(this.models, this.#usualModel(), hasToSee);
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

  /** The last ones that the user has chosen, if they are still there. */
  #usualToolModels(): Record<Makes, string> {
    const usual = (kind: Makes, able: Choice[]): string => {
      const last = localStorage.getItem(LAST_TOOL_MODEL[kind]) ?? "";
      return able.some(({ id }) => id === last) ? last : "";
    };
    return {
      image: usual("image", imageModels(this.models)),
      video: usual("video", videoModels(this.models)),
    };
  }

  #usualModel(): string {
    const last = localStorage.getItem(LAST_MODEL) ?? "";
    const names = chatModels(this.models);
    return names.includes(last) ? last : (names[0] ?? "");
  }
}
