<script lang="ts">
  import Attachments from "./Attachments.svelte";
  import Commands from "./Commands.svelte";
  import Icon from "./Icon.svelte";
  import Skills from "./Skills.svelte";
  import Spinner from "./Spinner.svelte";
  import Tools from "./Tools.svelte";
  import type { Chats } from "./chats.svelte";
  import { commandsFor, matching, split, type Command } from "./commands";
  import type { Studio } from "./editor/studio.svelte";
  import { chatModels } from "./models";
  import { ACCEPT } from "./pictures";

  interface Props {
    chats: Chats;
    studio: Studio;
    onsend: () => void;
  }

  let { chats, studio, onsend }: Props = $props();
  const chat = $derived(chats.open);
  const models = $derived(chatModels(chats.models));
  const canAttach = $derived(
    chats.models.some(({ can }) =>
      can.some((ability) => !["chat", "make_image"].includes(ability)),
    ),
  );
  let input = $state<HTMLTextAreaElement>();
  let picker = $state<HTMLInputElement>();
  let isOver = $state(false);
  /** The model of an old conversation can be gone. */
  const isKnown = $derived(models.includes(chat.model));

  const commands = $derived(commandsFor(chats.skills));
  let hasFocus = $state(false);
  /** The user does not want the list for this text. */
  let isDismissed = $state(false);
  let active = $state(0);
  const offered = $derived(
    hasFocus && !isDismissed ? matching(commands, chat.draft) : [],
  );

  // A phone would show its keyboard, which hides half of the conversation.
  $effect(() => {
    void chat;
    if (matchMedia("(hover: hover)").matches) {
      input?.focus();
    }
  });

  function press(event: KeyboardEvent): void {
    // While an input method composes a character, Enter only accepts it.
    if (event.isComposing) {
      return;
    }
    if (offered.length > 0 && pressInList(event)) {
      event.preventDefault();
    } else if (event.key === "Enter" && !event.shiftKey) {
      event.preventDefault();
      submit();
    }
  }

  /** Whether the key was for the list of commands. */
  function pressInList({ key, shiftKey }: KeyboardEvent): boolean {
    const chosen = offered[active];
    if (key === "ArrowDown") {
      active = (active + 1) % offered.length;
    } else if (key === "ArrowUp") {
      active = (active + offered.length - 1) % offered.length;
    } else if (key === "Escape") {
      isDismissed = true;
    } else if (chosen && !shiftKey && (key === "Enter" || key === "Tab")) {
      run(chosen, "");
    } else {
      return false;
    }
    return true;
  }

  function write(text: string): void {
    active = 0;
    isDismissed = false;
    const found = split(commands, text);
    if (found) {
      run(found.command, found.rest);
    } else {
      chat.draft = text;
    }
  }

  function run({ name }: Command, rest: string): void {
    chat.draft = rest;
    if (!chat.pinned.includes(name)) {
      void chat.pin(name, true);
    }
  }

  function submit(): void {
    if (chat.canSend) {
      onsend();
    }
  }

  function pick(event: Event & { currentTarget: HTMLInputElement }): void {
    void chat.attach([...(event.currentTarget.files ?? [])]);
    // Otherwise the same file cannot be chosen again.
    event.currentTarget.value = "";
  }

  function paste(event: ClipboardEvent): void {
    const files = [...(event.clipboardData?.files ?? [])];
    // Office programs copy text also as a picture.
    const hasText = event.clipboardData?.types.includes("text/plain");
    if (canAttach && files.length > 0 && !hasText) {
      event.preventDefault();
      void chat.attach(files);
    }
  }

  const hasFiles = (event: DragEvent): boolean =>
    canAttach && (event.dataTransfer?.types.includes("Files") ?? false);

  function drag(event: DragEvent): void {
    if (hasFiles(event)) {
      // Without this, the browser opens the file.
      event.preventDefault();
      isOver = true;
    }
  }

  function drop(event: DragEvent): void {
    isOver = false;
    if (hasFiles(event)) {
      event.preventDefault();
      void chat.attach([...(event.dataTransfer?.files ?? [])]);
    }
  }

  const placeholder = $derived(
    commands.length > 0
      ? "Write a message, or / for commands"
      : "Write a message",
  );
</script>

<svelte:window
  ondragover={drag}
  ondrop={drop}
  ondragleave={(event) => {
    // Only when it leaves the window, not for each element.
    if (event.relatedTarget === null) {
      isOver = false;
    }
  }}
/>

<form
  onsubmit={(event) => {
    event.preventDefault();
    submit();
  }}
>
  <div class={{ box: true, over: isOver }}>
    {#if chat.attachments.length > 0}
      <Attachments {chat} {studio} />
    {/if}
    {#if offered.length > 0}
      <Commands
        id="commands"
        commands={offered}
        {active}
        onchoose={(command) => run(command, "")}
      />
    {/if}
    <textarea
      bind:this={input}
      bind:value={() => chat.draft, write}
      onkeydown={press}
      onfocus={() => (hasFocus = true)}
      onblur={() => (hasFocus = false)}
      onpaste={paste}
      rows="1"
      {placeholder}
      aria-label="Message"
      aria-autocomplete="list"
      aria-controls={offered.length > 0 ? "commands" : undefined}
      aria-activedescendant={offered.length > 0
        ? `commands-${active}`
        : undefined}></textarea>
    {#if chat.obstacle}
      <p class="note" role="status">{chat.obstacle}</p>
    {:else if chat.waiting}
      <p class="note" role="status">
        <Spinner />
        Waiting for the picture…
      </p>
    {/if}
    <div class="row">
      {#if canAttach}
        <input
          bind:this={picker}
          type="file"
          accept={ACCEPT}
          multiple
          hidden
          onchange={pick}
        />
        <button
          type="button"
          class="icon"
          aria-label="Attach pictures"
          title="Attach pictures"
          onclick={() => picker?.click()}
        >
          <Icon name="picture" />
        </button>
      {/if}
      <select
        aria-label="Model"
        disabled={chat.answering}
        value={chat.model}
        onchange={(event) => void chat.setModel(event.currentTarget.value)}
      >
        {#if !isKnown}
          <option value={chat.model} disabled>
            {chat.model ? `${chat.model} (not available)` : "No model"}
          </option>
        {/if}
        {#each models as model (model)}
          <option value={model}>{model}</option>
        {/each}
      </select>
      {#if chats.servers.length > 0}
        <Tools {chats} />
      {/if}
      {#if chats.skills.length > 0}
        <Skills {chats} />
      {/if}
      {#if chat.answering}
        <button
          type="button"
          class="icon primary send"
          aria-label="Stop"
          title="Stop"
          onclick={() => chat.stop()}
        >
          <Icon name="stop" />
        </button>
      {:else}
        <button
          class="icon primary send"
          aria-label="Send"
          title="Send"
          disabled={!chat.canSend}
        >
          <Icon name="send" />
        </button>
      {/if}
    </div>
  </div>
</form>

<style>
  form {
    padding: 0 1rem 1rem;
  }

  .box {
    /* The menus lie above it. */
    position: relative;
    max-width: 46rem;
    margin: 0 auto;
    padding: 0.5rem;
    border: 1px solid var(--axis);
    border-radius: 10px;
    background: var(--surface);
  }

  .box:focus-within {
    border-color: var(--accent);
  }

  .over {
    border: 1px dashed var(--accent);
  }

  .note {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    margin: 0;
    padding: 0.25rem 0.5rem;
    color: var(--ink-2);
    font-size: 13px;
  }

  textarea {
    display: block;
    width: 100%;
    max-height: 40dvh;
    padding: 0.4rem 0.5rem;
    border: 0;
    outline: 0;
    background: none;
    color: var(--ink);
    /* Smaller text makes iPhones zoom in. */
    font: inherit;
    font-size: 16px;
    resize: none;
    field-sizing: content;
  }

  .row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.5rem;
  }

  .send {
    margin-left: auto;
  }

  select {
    min-width: 0;
    max-width: 100%;
    padding: 0.25rem;
    border: 0;
    border-radius: 6px;
    background: var(--surface);
    color: var(--ink-2);
    font: inherit;
    font-size: 13px;
    text-overflow: ellipsis;
  }
</style>
