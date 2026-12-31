<script lang="ts">
  import Composer from "./Composer.svelte";
  import Icon from "./Icon.svelte";
  import Message from "./Message.svelte";
  import { getFile } from "./api";
  import type { Chats } from "./chats.svelte";
  import type { Studio } from "./editor/studio.svelte";
  import { pictureWork, type PictureActions } from "./items";

  interface Props {
    chats: Chats;
    studio: Studio;
    onmenu: () => void;
    /** Opens the notes. */
    onmemory?: (() => void) | undefined;
  }

  let { chats, studio, onmenu, onmemory }: Props = $props();
  const chat = $derived(chats.open);
  const last = $derived(chat.entries.at(-1));

  const actions: PictureActions = {
    use: (file) => chat.use(file),
    edit: (file) =>
      void studio.edit(() => getFile(file.id), file.name, { chat }),
  };

  let scroller = $state<HTMLElement>();
  /** Whether the user is at the end, and wants to see new text. */
  let following = true;

  /** When the user last did something that can scroll up. */
  let touched = -Infinity;

  function noteTouch(event: Event): void {
    if (!(event instanceof WheelEvent && event.deltaY >= 0)) {
      touched = performance.now();
    }
  }

  /** New text moves the end away, and the browser corrects the position. Only the user leaves. */
  function noteScroll(): void {
    if (!scroller) {
      return;
    }
    const { scrollHeight, scrollTop, clientHeight } = scroller;
    if (scrollHeight - scrollTop - clientHeight < 40) {
      following = true;
    } else if (performance.now() - touched < 1000) {
      following = false;
    }
  }

  function watch(node: HTMLElement): () => void {
    const names = ["wheel", "touchmove", "pointerdown", "keydown"];
    const options = { passive: true };
    for (const name of names) {
      node.addEventListener(name, noteTouch, options);
    }
    return () => {
      for (const name of names) {
        node.removeEventListener(name, noteTouch);
      }
    };
  }

  function toEnd(): void {
    scroller?.scrollTo({ top: scroller.scrollHeight });
  }

  /**
   * Runs whenever the content becomes longer, also when a picture or a detail opens, and when the
   * keyboard of a phone leaves less room for it.
   */
  function follow(content: HTMLElement): () => void {
    const observer = new ResizeObserver(() => {
      if (following) {
        toEnd();
      }
    });
    observer.observe(content);
    if (content.parentElement) {
      observer.observe(content.parentElement);
    }
    return () => observer.disconnect();
  }

  // Another conversation begins at its end.
  $effect(() => {
    void chat;
    following = true;
    toEnd();
  });

  function send(): void {
    following = true;
    // A click just before does not mean that the user scrolls.
    touched = -Infinity;
    void chat.send();
  }
</script>

<main>
  <header>
    <button class="icon menu" aria-label="Conversations" onclick={onmenu}>
      <Icon name="menu" />
    </button>
    <h1>{chat.title || "New chat"}</h1>
  </header>
  <div
    class="scroller"
    bind:this={scroller}
    {@attach watch}
    onscroll={noteScroll}
  >
    <div class="content" {@attach follow}>
      {#if chat.loading && chat.entries.length === 0}
        <p class="note" role="status">Loading…</p>
      {:else if chat.entries.length === 0 && !chat.problem}
        <p class="welcome">What can I do for you?</p>
      {/if}
      {#each chat.entries as entry, index (index)}
        <Message
          {entry}
          answering={chat.answering && entry === last}
          work={pictureWork(chat.entries[index - 1])}
          {actions}
          {onmemory}
          ondecide={(question, decision) => chat.decide(question, decision)}
          onagain={entry === last && !chat.answering && !chat.problem
            ? () => chat.again()
            : undefined}
        />
      {/each}
      {#if chat.cutOff}
        <p class="note">The answer ended at the limit for its length.</p>
      {/if}
      {#if chat.problem}
        <div class="problem">
          <p role="alert">
            {chat.problem.text}
            {#if chat.problem.detail}
              <span class="detail">{chat.problem.detail}</span>
            {/if}
          </p>
          {#if last && !chat.answering}
            <button onclick={() => chat.retry()}>Try again</button>
          {/if}
        </div>
      {:else if last?.role === "user" && !chat.answering && !chat.loading}
        <div class="problem">
          <p class="note">This message has no answer.</p>
          <button onclick={() => chat.retry()}>Try again</button>
        </div>
      {/if}
    </div>
  </div>
  <Composer {chats} {studio} onsend={send} />
</main>

<style>
  main {
    display: grid;
    grid-template-rows: auto minmax(0, 1fr) auto;
    /* Otherwise a long title makes everything wider than the screen. */
    grid-template-columns: minmax(0, 1fr);
    min-width: 0;
    min-height: 0;
  }

  header {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    padding: 0.6rem 1rem;
    border-bottom: 1px solid var(--grid);
  }

  h1 {
    margin: 0;
    overflow: hidden;
    font-size: 15px;
    font-weight: 600;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .menu {
    display: none;
  }

  .scroller {
    overflow-y: auto;
  }

  .content {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 1.5rem;
    max-width: 48rem;
    margin: 0 auto;
    padding: 1.5rem 1rem;
  }

  .welcome {
    margin: 20vh 0 0;
    font-size: 24px;
    text-align: center;
  }

  .note {
    margin: 0;
    color: var(--ink-2);
  }

  .problem {
    display: grid;
    justify-items: start;
    gap: 0.75rem;
  }

  .detail {
    display: block;
    color: var(--ink-2);
    font-size: 13px;
  }

  @media (max-width: 48rem) {
    .menu {
      display: block;
    }
  }
</style>
