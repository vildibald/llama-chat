import * as api from "../api";
import type { Chat, Chats } from "../chats.svelte";
import { TYPES } from "../pictures";
import { route } from "../route.svelte";
import { Board } from "./board";
import { Change, MAX_SIDE } from "./change.svelte";
import { Drawing, Options } from "./drawing.svelte";
import { within, type Size } from "./geometry";

/** See pictures.rs. */
const MAX_BYTES = 20 << 20;
/** Photos with more as PNG are saved as JPEG. */
const MAX_PNG_BYTES = 10 << 20;
/** Enough for a model to see what a picture shows. */
const PREVIEW_SIDE = 512;

/** Where a picture came from, and where it goes back to. */
export interface Origin {
  chat: Chat;
  /** The address of the attachment that it replaces. */
  attachment?: string;
}

/** The editor: the pictures of the user, and the one that is open. */
export class Studio {
  list = $state.raw<api.PictureInfo[]>([]);
  /** Null while nothing is open, or if the server could not store it. */
  id = $state<string | null>(null);
  name = $state("");
  versions = $state.raw<api.Version[]>([]);
  /** The version that is open or was saved last. */
  version = $state<number | null>(null);
  drawing = $state.raw<Drawing | null>(null);
  problem = $state("");
  note = $state("");
  busy = $state(false);
  /** Asks what to do with unsaved changes. */
  asking = $state.raw<((answer: "save" | "discard" | "stay") => void) | null>(
    null,
  );
  readonly options = new Options();
  readonly change: Change;

  readonly #chats: Chats;
  #origin: Origin | null = null;
  #saving: Promise<boolean> | null = null;
  /** The open picture began empty, so it gets its name when there is something on it. */
  #isUnnamed = false;

  constructor(chats: Chats) {
    this.#chats = chats;
    this.change = new Change(chats);
  }

  get changed(): boolean {
    // A result has taken time, so it does not just get lost.
    return (
      (this.drawing?.changed ?? false) ||
      (this.drawing?.hasTyped ?? false) ||
      this.change.result !== null
    );
  }

  /** The address of what is open. */
  get path(): string {
    return this.id === null ? "/editor" : `/editor/${this.id}`;
  }

  async load(): Promise<void> {
    await this.#try(async () => {
      this.list = await api.getPictures();
    });
  }

  go(id: string | null): void {
    route.go(id === null ? "/editor" : `/editor/${id}`);
    void this.show(route.path);
  }

  /** Opens the picture of the address, or lets the user choose one. */
  async show(path: string): Promise<void> {
    const id = /^\/editor\/(\w+)$/.exec(path)?.[1] ?? null;
    if (id !== null && id === this.id) {
      return;
    }
    if (!(await this.#mayClose())) {
      route.replace(this.path);
      return;
    }
    this.#close();
    if (id !== null) {
      await this.#try(async () => {
        const { name, versions } = await api.getPicture(id);
        const last = versions.at(-1);
        if (last && route.path === path) {
          const content = await api.getVersion(id, last.id);
          const { board } = await decode(content);
          this.#open(board, name);
          this.id = id;
          this.versions = versions;
          this.version = last.id;
        }
      });
    }
  }

  /** Begins with a picture of the user or of a conversation. */
  async edit(
    load: () => Promise<Blob>,
    name: string,
    origin: Origin | null = null,
  ): Promise<void> {
    if (!route.isEditor) {
      route.go(this.path);
    }
    if (!(await this.#mayClose())) {
      return;
    }
    this.#close();
    route.replace(this.path);
    await this.#try(async () => {
      const file = await load();
      const { board, isSmaller } = await decode(file);
      this.#open(board, name.replace(/\.\w+$/, "").trim() || "Picture");
      this.#origin = origin;
      if (isSmaller) {
        this.note = `The picture was made smaller, because the editor takes up to ${MAX_SIDE} pixels on a side.`;
      }
      const isKept = !isSmaller && file.size <= MAX_BYTES;
      await this.#store(isKept ? file : await encode(board));
      this.#findName(board);
    });
  }

  /** Begins with a picture that a model makes from a text. */
  async make(prompt: string, size: Size): Promise<void> {
    const picture = await this.change.make(prompt, size);
    if (!picture || !(await this.#mayClose())) {
      return;
    }
    this.#close();
    route.replace(this.path);
    await this.#try(async () => {
      const board = new Board(picture, size);
      this.#open(board, toName(prompt));
      await this.#store(await encode(board));
      this.#findName(board, prompt);
    });
  }

  /** Puts the result of a model into the picture. It took time, so it is saved at once. */
  async keep(): Promise<void> {
    if (this.drawing) {
      this.change.apply(this.drawing);
      await this.save();
    }
  }

  /** Begins with an empty picture. Without a color, it is transparent. */
  async create(size: Size, color: string | null): Promise<void> {
    if (!(await this.#mayClose())) {
      return;
    }
    this.#close();
    route.replace(this.path);
    await this.#try(async () => {
      const board = new Board(null, size);
      if (color) {
        board.draw((layer) => {
          layer.fillStyle = color;
          layer.fillRect(0, 0, size.width, size.height);
        });
        board.apply(board.all);
        board.history.clear();
      }
      this.#open(board, "Picture");
      await this.#store(await encode(board));
      this.#isUnnamed = this.drawing?.board === board;
    });
  }

  /** Whether it is saved now. */
  async save(): Promise<boolean> {
    const { drawing } = this;
    if (!drawing || this.busy) {
      return false;
    }
    this.#saving = this.#try(async () => {
      this.#finish(drawing);
      const content = await encode(drawing.board);
      // What is drawn while it is being saved is a new change.
      drawing.changed = false;
      try {
        await this.#store(content);
      } catch (error) {
        drawing.changed = true;
        throw error;
      }
      if (this.#isUnnamed) {
        this.#findName(drawing.board);
      }
    });
    return this.#saving;
  }

  async openVersion(version: number): Promise<void> {
    const { id, name } = this;
    if (id === null || !(await this.#mayClose())) {
      return;
    }
    await this.#try(async () => {
      const { board } = await decode(await api.getVersion(id, version));
      if (this.id === id) {
        this.#open(board, name);
        this.version = version;
      }
    });
  }

  async deleteVersion(version: number): Promise<void> {
    const { id } = this;
    await this.#try(async () => {
      if (id !== null) {
        await api.deleteVersion(id, version);
        this.versions = this.versions.filter((known) => known.id !== version);
      }
    });
  }

  async rename(id: string, name: string): Promise<void> {
    await this.#try(async () => {
      this.#update(await api.renamePicture(id, name));
      if (id === this.id) {
        this.name = name;
        this.#isUnnamed = false;
      }
    });
  }

  async remove(id: string): Promise<void> {
    await this.#try(async () => {
      try {
        await api.deletePicture(id);
      } catch (error) {
        if (!api.isCode(error, "not-found")) {
          throw error;
        }
      }
      this.list = this.list.filter((picture) => picture.id !== id);
      if (id === this.id) {
        this.#close();
        if (route.isEditor) {
          route.replace("/editor");
        }
      }
    });
  }

  /** Attaches the picture to the next message, where it came from or in a new conversation. */
  async send(): Promise<void> {
    const { drawing } = this;
    if (!drawing) {
      return;
    }
    this.#finish(drawing);
    if (this.changed && !(await this.save())) {
      return;
    }
    await this.#try(async () => {
      const file = await this.#file(drawing);
      const [chats, origin] = [this.#chats, this.#origin];
      if (origin && chats.open === origin.chat) {
        route.go(chats.path);
        const { attachments } = chats.open;
        const at = attachments.findIndex(
          ({ url }) => url === origin.attachment,
        );
        if (at >= 0) {
          chats.open.detach(at);
        }
      } else {
        chats.go(origin?.chat.id ?? null);
      }
      // The attachment is gone, so the next time it is a new one.
      this.#origin = { chat: chats.open };
      await chats.open.attach([file]);
    });
  }

  async download(): Promise<void> {
    const { drawing } = this;
    if (drawing) {
      this.#finish(drawing);
      await this.#try(async () => {
        const file = await this.#file(drawing);
        const link = document.createElement("a");
        link.href = URL.createObjectURL(file);
        link.download = file.name;
        link.click();
        setTimeout(() => URL.revokeObjectURL(link.href), 60_000);
      });
    }
  }

  async #file(drawing: Drawing): Promise<File> {
    const content = await encode(drawing.board);
    const extension = content.type === "image/png" ? "png" : "jpg";
    const name = `${this.name}.${extension}`;
    return new File([content], name, { type: content.type });
  }

  /** Applies what the user already sees. */
  #finish(drawing: Drawing): void {
    this.change.apply(drawing);
    drawing.finish();
  }

  #open(board: Board, name: string): void {
    this.change.reset();
    this.drawing = new Drawing(board, this.options);
    this.name = name;
  }

  #close(): void {
    this.change.reset();
    this.drawing = null;
    this.id = null;
    this.name = "";
    this.versions = [];
    this.version = null;
    this.#origin = null;
    this.#isUnnamed = false;
    this.problem = "";
    this.note = "";
  }

  /** Adds a version, or the whole picture if the server does not have it yet. */
  async #store(content: Blob): Promise<void> {
    const { id, drawing } = this;
    if (id === null) {
      const added = await api.addPicture(this.name, content);
      this.#update(added);
      const { versions } = await api.getPicture(added.id);
      if (this.drawing === drawing) {
        this.id = added.id;
        this.versions = versions;
        this.version = versions.at(-1)?.id ?? null;
        if (route.isEditor) {
          route.replace(this.path);
        }
      }
      return;
    }
    const version = await api.addVersion(id, content);
    this.#update({ id, name: this.name, updated_at: version.created_at });
    if (this.id === id) {
      this.versions = [...this.versions, version];
      this.version = version.id;
    }
  }

  /** A model finds a name for the picture that was just stored. Nothing waits for it. */
  #findName(board: Board, description = ""): void {
    const { id } = this;
    const model = this.#chats.namer(description === "");
    if (id === null || this.drawing?.board !== board || model === undefined) {
      return;
    }
    this.#isUnnamed = false;
    const source = description
      ? { description }
      : { preview: board.preview(PREVIEW_SIDE) };
    void api.namePicture(id, model, source).then(
      (picture) => {
        // It may be deleted by now.
        if (this.list.some((known) => known.id === id)) {
          this.#update(picture);
        }
        if (this.id === id) {
          this.name = picture.name;
        }
      },
      () => {
        // Then it keeps the name that it has.
      },
    );
  }

  /** Moves a picture to the place that it has on the server. */
  #update(picture: api.PictureInfo): void {
    const others = this.list.filter(({ id }) => id !== picture.id);
    this.list = [...others, picture].sort(
      (a, b) => b.updated_at - a.updated_at,
    );
  }

  async #mayClose(): Promise<boolean> {
    // Large pictures take a moment, and are no longer changed after it.
    await this.#saving;
    if (!this.changed) {
      return true;
    }
    this.asking?.("stay");
    const answer = await new Promise<"save" | "discard" | "stay">(
      (resolve) => (this.asking = resolve),
    );
    this.asking = null;
    return answer === "save" ? this.save() : answer === "discard";
  }

  /** Shows what goes wrong. The picture stays open, also when the session has ended. */
  async #try(work: () => Promise<void>): Promise<boolean> {
    this.problem = "";
    this.busy = true;
    try {
      await work();
      return true;
    } catch (error) {
      this.problem = api.explain(error);
      return false;
    } finally {
      this.busy = false;
    }
  }
}

/** The beginning of a text, without half a word. */
function toName(text: string): string {
  const line = text.trim().split("\n")[0] ?? "";
  return line.length <= 40
    ? line
    : line.slice(0, 41).replace(/\s*\S*$/, "") || line.slice(0, 40);
}

/** Reads a picture, and makes it smaller if it is too large. */
async function decode(
  file: Blob,
): Promise<{ board: Board; isSmaller: boolean }> {
  if (!TYPES.includes(file.type)) {
    throw new api.ApiError("not-a-picture");
  }
  let bitmap: ImageBitmap;
  try {
    bitmap = await createImageBitmap(file, { imageOrientation: "from-image" });
  } catch {
    throw new api.ApiError("not-a-picture");
  }
  const size = within(bitmap, MAX_SIDE);
  const board = new Board(bitmap, size);
  const isSmaller = size.width < bitmap.width || size.height < bitmap.height;
  bitmap.close();
  return { board, isSmaller };
}

async function encode(board: Board): Promise<Blob> {
  const png = await board.toBlob("image/png");
  const isPhoto = png.size > MAX_PNG_BYTES && board.isOpaque();
  return isPhoto ? board.toBlob("image/jpeg") : png;
}
