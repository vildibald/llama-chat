<script lang="ts">
  import Icon from "./Icon.svelte";
  import type { Chats } from "./chats.svelte";
  import type { Summary } from "./events";

  interface Props {
    chats: Chats;
    username: string;
    /** Whether it lies over the conversation on a small screen. */
    open: boolean;
    onlogout: () => void;
    /** Only for admins. */
    onannounce?: (() => void) | undefined;
  }

  let {
    chats,
    username,
    open = $bindable(),
    onlogout,
    onannounce,
  }: Props = $props();
  let renaming = $state<string | null>(null);
  let title = $state("");
  let deleting = $state<Summary | null>(null);
  let dialog = $state<HTMLDialogElement>();

  const name = (chat: Summary): string => chat.title || "New chat";

  function go(event: MouseEvent, id: string | null): void {
    // Lets the browser open other tabs and windows.
    if (event.ctrlKey || event.metaKey || event.shiftKey) {
      return;
    }
    event.preventDefault();
    chats.go(id);
    open = false;
  }

  function rename(chat: Summary): void {
    renaming = chat.id;
    title = chat.title;
  }

  function saveTitle(): void {
    const id = renaming;
    renaming = null;
    const text = title.trim();
    const before = chats.list.find((chat) => chat.id === id)?.title;
    if (id !== null && text && text !== before) {
      void chats.rename(id, text);
    }
  }

  function askToDelete(chat: Summary): void {
    deleting = chat;
    dialog?.showModal();
  }

  function remove(): void {
    if (deleting) {
      void chats.remove(deleting.id);
    }
    dialog?.close();
  }

  function focus(input: HTMLInputElement): void {
    input.focus();
    input.select();
  }
</script>

<svelte:window
  onkeydown={(event) => {
    if (event.key === "Escape") {
      open = false;
    }
  }}
/>

{#if open}
  <button
    class="shade"
    aria-label="Close the menu"
    onclick={() => (open = false)}
  ></button>
{/if}

<nav class={{ open }} aria-label="Conversations">
  <div class="top">
    <a class="new" href="/" onclick={(event) => go(event, null)}>
      <Icon name="plus" /> New chat
    </a>
    <button
      class="icon close"
      aria-label="Close"
      onclick={() => (open = false)}
    >
      <Icon name="close" />
    </button>
  </div>
  {#if chats.problem}
    <p role="alert">{chats.problem}</p>
  {/if}
  <ul>
    {#each chats.list as chat (chat.id)}
      <li class={{ current: chat.id === chats.open.id }}>
        {#if renaming === chat.id}
          <input
            {@attach focus}
            bind:value={title}
            aria-label="Title"
            maxlength="200"
            onblur={saveTitle}
            onkeydown={(event) => {
              if (event.key === "Enter") {
                saveTitle();
              } else if (event.key === "Escape") {
                renaming = null;
              }
            }}
          />
        {:else}
          <a
            href="/c/{chat.id}"
            title={name(chat)}
            aria-current={chat.id === chats.open.id ? "page" : undefined}
            onclick={(event) => go(event, chat.id)}
          >
            {name(chat)}
          </a>
          {#if chats.running.has(chat.id)}
            <span class="running" role="img" aria-label="Is being answered"
            ></span>
          {/if}
          <span class="actions">
            <button
              class="icon"
              aria-label="Rename {name(chat)}"
              onclick={() => rename(chat)}
            >
              <Icon name="edit" />
            </button>
            <button
              class="icon"
              aria-label="Delete {name(chat)}"
              onclick={() => askToDelete(chat)}
            >
              <Icon name="delete" />
            </button>
          </span>
        {/if}
      </li>
    {/each}
  </ul>
  {#if chats.next !== null}
    <button class="more" onclick={() => chats.more()}>Show more</button>
  {/if}
  <div class="bottom">
    <span class="user">{username}</span>
    {#if onannounce}
      <button
        class="icon"
        aria-label="Edit announcements"
        title="Announcements"
        onclick={onannounce}
      >
        <Icon name="announce" />
      </button>
    {/if}
    <button
      class="icon"
      aria-label="Log out"
      title="Log out"
      onclick={onlogout}
    >
      <Icon name="logout" />
    </button>
  </div>
</nav>

<dialog bind:this={dialog} class="card" aria-labelledby="delete-title">
  <h2 id="delete-title">Delete this conversation?</h2>
  <p>“{deleting ? name(deleting) : ""}” will be gone for good.</p>
  <div class="buttons">
    <button onclick={() => dialog?.close()}>Cancel</button>
    <button class="danger" onclick={remove}>Delete</button>
  </div>
</dialog>

<style>
  nav {
    display: flex;
    flex-direction: column;
    gap: 0.5rem;
    min-height: 0;
    padding: 0.75rem;
    background: var(--surface);
    border-right: 1px solid var(--border);
  }

  .top,
  .bottom {
    display: flex;
    align-items: center;
    gap: 0.5rem;
  }

  .new {
    display: flex;
    flex: 1;
    align-items: center;
    gap: 0.5rem;
    padding: 0.5rem 0.75rem;
    border: 1px solid var(--axis);
    border-radius: 6px;
    color: var(--ink);
    text-decoration: none;
  }

  .new:hover {
    border-color: var(--ink-2);
  }

  .close,
  .shade {
    display: none;
  }

  ul {
    flex: 1;
    min-height: 0;
    margin: 0;
    padding: 0;
    overflow-y: auto;
    list-style: none;
  }

  li {
    display: flex;
    align-items: center;
    border-radius: 6px;
  }

  li:hover,
  li:focus-within {
    background: var(--plane);
  }

  .current,
  .current:hover {
    background: var(--track);
  }

  li a {
    flex: 1;
    min-width: 0;
    padding: 0.4rem 0.75rem;
    overflow: hidden;
    color: var(--ink);
    text-decoration: none;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  li a:focus-visible {
    outline-offset: -2px;
  }

  li input {
    width: 100%;
    padding: 0.35rem 0.7rem;
  }

  /* Takes no room from the title until it is needed. */
  .actions {
    display: none;
  }

  li:hover .actions,
  li:focus-within .actions,
  .current .actions {
    display: flex;
  }

  .running {
    flex: none;
    width: 0.5rem;
    height: 0.5rem;
    margin: 0 0.5rem;
    border-radius: 50%;
    background: var(--accent);
    animation: pulse 1.2s ease-in-out infinite alternate;
  }

  @keyframes pulse {
    to {
      opacity: 0.25;
    }
  }

  .bottom {
    padding-top: 0.5rem;
    border-top: 1px solid var(--grid);
  }

  .user {
    flex: 1;
    overflow: hidden;
    padding-left: 0.75rem;
    color: var(--ink-2);
    text-overflow: ellipsis;
  }

  dialog {
    width: min(24rem, calc(100vw - 2rem));
    color: var(--ink);
  }

  dialog::backdrop {
    background: rgb(0 0 0 / 40%);
  }

  h2,
  dialog p {
    margin: 0 0 1rem;
    overflow-wrap: anywhere;
  }

  h2 {
    font-size: 17px;
  }

  .buttons {
    display: flex;
    justify-content: end;
    gap: 0.5rem;
  }

  .danger {
    border-color: var(--critical);
    color: var(--critical);
  }

  @media (max-width: 48rem) {
    nav {
      position: fixed;
      inset: 0 auto 0 0;
      z-index: 2;
      width: min(20rem, 85vw);
      transform: translateX(-100%);
      visibility: hidden;
      transition:
        transform 0.2s,
        visibility 0.2s;
    }

    nav.open {
      transform: none;
      visibility: visible;
    }

    .close {
      display: block;
    }

    .shade {
      position: fixed;
      inset: 0;
      z-index: 1;
      display: block;
      border: 0;
      border-radius: 0;
      background: rgb(0 0 0 / 40%);
    }
  }

  @media (prefers-reduced-motion: reduce) {
    nav {
      transition: none;
    }

    .running {
      animation: none;
    }
  }
</style>
