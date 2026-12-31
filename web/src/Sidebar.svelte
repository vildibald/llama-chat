<script lang="ts">
  import Icon from "./Icon.svelte";
  import SidebarList from "./SidebarList.svelte";
  import type { Chats } from "./chats.svelte";
  import type { Studio } from "./editor/studio.svelte";
  import { route } from "./route.svelte";

  interface Props {
    chats: Chats;
    studio: Studio;
    username: string;
    /** Whether it lies over the conversation on a small screen. */
    open: boolean;
    onlogout: () => void;
    /** Unless the operator has switched the memory off. */
    onmemory?: (() => void) | undefined;
    /** Only for admins. */
    onannounce?: (() => void) | undefined;
    onprefer?: (() => void) | undefined;
  }

  let {
    chats,
    studio,
    username,
    open = $bindable(),
    onlogout,
    onmemory,
    onannounce,
    onprefer,
  }: Props = $props();

  /** What is open stays as it is, with what is not sent or saved yet. */
  function go(event: MouseEvent, to: () => void): void {
    // Lets the browser open other tabs and windows.
    if (event.ctrlKey || event.metaKey || event.shiftKey) {
      return;
    }
    event.preventDefault();
    to();
    open = false;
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

<nav
  class={{ open }}
  aria-label={route.isEditor ? "Pictures" : "Conversations"}
>
  <div class="top">
    {#if route.isEditor}
      <a
        class="new"
        href="/editor"
        onclick={(event) => go(event, () => studio.go(null))}
      >
        <Icon name="plus" /> New picture
      </a>
    {:else}
      <a
        class="new"
        href="/"
        onclick={(event) => go(event, () => chats.go(null))}
      >
        <Icon name="plus" /> New chat
      </a>
    {/if}
    <button
      class="icon close"
      aria-label="Close"
      onclick={() => (open = false)}
    >
      <Icon name="close" />
    </button>
  </div>
  <div class="parts">
    <a
      href={chats.path}
      aria-current={route.isEditor ? undefined : "true"}
      onclick={(event) => go(event, () => route.go(chats.path))}
    >
      <Icon name="chats" /> Chats
    </a>
    <a
      href={studio.path}
      aria-current={route.isEditor ? "true" : undefined}
      onclick={(event) => go(event, () => route.go(studio.path))}
    >
      <Icon name="editor" /> Editor
    </a>
  </div>
  {#if route.isEditor}
    <SidebarList
      kind="picture"
      entries={studio.list.map(({ id, name }) => ({
        id,
        name,
        href: `/editor/${id}`,
      }))}
      current={studio.id}
      onopen={(id) => {
        studio.go(id);
        open = false;
      }}
      onrename={(id, name) => studio.rename(id, name)}
      ondelete={(id) => studio.remove(id)}
    />
  {:else}
    {#if chats.problem}
      <p role="alert">{chats.problem}</p>
    {/if}
    <SidebarList
      kind="conversation"
      entries={chats.list.map(({ id, title }) => ({
        id,
        name: title || "New chat",
        href: `/c/${id}`,
        busy: chats.running.has(id),
        asking: chats.running.get(id)?.asking ?? false,
      }))}
      current={chats.open.id}
      onopen={(id) => {
        chats.go(id);
        open = false;
      }}
      onrename={(id, title) => chats.rename(id, title)}
      ondelete={(id) => chats.remove(id)}
    />
    {#if chats.next !== null}
      <button class="more" onclick={() => chats.more()}>Show more</button>
    {/if}
  {/if}
  <div class="bottom">
    <span class="user">{username}</span>
    {#if onmemory}
      <button
        class="icon"
        aria-label="Memory"
        title="Memory"
        onclick={onmemory}
      >
        <Icon name="memory" />
      </button>
    {/if}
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
    {#if onprefer}
      <button
        class="icon"
        aria-label="Preferred models"
        title="Preferred models"
        onclick={onprefer}
      >
        <Icon name="models" />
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

  .parts {
    display: flex;
    gap: 0.25rem;
  }

  .parts a {
    display: flex;
    flex: 1;
    align-items: center;
    justify-content: center;
    gap: 0.4rem;
    padding: 0.3rem 0.5rem;
    border-radius: 6px;
    color: var(--ink-2);
    font-size: 13px;
    text-decoration: none;
  }

  .parts a:hover {
    color: var(--ink);
  }

  .parts a[aria-current] {
    background: var(--track);
    color: var(--ink);
  }

  .close,
  .shade {
    display: none;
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
  }
</style>
