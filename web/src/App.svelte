<script lang="ts">
  import AnnouncementEditor from "./AnnouncementEditor.svelte";
  import Announcements from "./Announcements.svelte";
  import Conversation from "./Conversation.svelte";
  import Login from "./Login.svelte";
  import Memory from "./Memory.svelte";
  import PreferredModels from "./PreferredModels.svelte";
  import Sidebar from "./Sidebar.svelte";
  import { Board } from "./announcements.svelte";
  import { ApiError, explain, getUser, isCode, logout } from "./api";
  import { Chats } from "./chats.svelte";
  import Editor from "./editor/Editor.svelte";
  import { Studio } from "./editor/studio.svelte";
  import { route } from "./route.svelte";

  let username = $state<string | null>(null);
  let isAdmin = $state(false);
  let board = $state.raw(new Board());
  /** Whether an admin edits the announcements. */
  let announcing = $state(false);
  /** Whether an admin sets the preferred models. */
  let preferring = $state(false);
  let hasMemory = $state(false);
  /** Whether the user looks at the notes. */
  let remembering = $state(false);
  let chats = $state.raw<Chats | null>(null);
  let studio = $state.raw<Studio | null>(null);
  let message = $state(takeLoginError());
  let loading = $state(true);
  /** Only matters on small screens. */
  let menu = $state(false);

  /** The server sends the browser back with this after a failed single sign-on. */
  function takeLoginError(): string {
    const code = new URLSearchParams(location.search).get("login_error");
    if (code === null) {
      return "";
    }
    route.replace(location.pathname);
    return explain(new ApiError(code));
  }

  function end(text: string): void {
    username = null;
    chats = null;
    studio = null;
    menu = false;
    announcing = false;
    preferring = false;
    remembering = false;
    message = text;
  }

  async function load(): Promise<void> {
    try {
      const user = await getUser();
      if (user) {
        message = "";
        const all = new Chats((error) => end(explain(error)));
        username = user.username;
        isAdmin = user.admin;
        hasMemory = user.memory;
        board = new Board();
        chats = all;
        studio = new Studio(all);
        all.show(route.path);
        if (route.isEditor) {
          void studio.show(route.path);
        }
        await Promise.all([all.load(), studio.load()]);
      }
    } catch (error) {
      message = explain(error);
    } finally {
      loading = false;
    }
  }

  async function leave(): Promise<void> {
    chats?.stopAll();
    try {
      await logout();
    } catch (error) {
      // The session has ended before, which is what the user wants.
      if (!isCode(error, "not-logged-in")) {
        if (chats) {
          chats.problem = explain(error);
        }
        return;
      }
    }
    route.replace("/");
    end("");
  }

  function travel(): void {
    route.read();
    if (route.isEditor) {
      void studio?.show(route.path);
    } else if (chats && chats.path !== route.path) {
      // Otherwise it is still open, maybe with a message that is not sent yet.
      chats.show(route.path);
    }
  }

  /** Leaving the page stops the answers, and forgets what is not saved. */
  function warn(event: BeforeUnloadEvent): void {
    if ((chats && chats.running.size > 0) || studio?.changed) {
      event.preventDefault();
    }
  }

  void load();
</script>

<svelte:window onpopstate={travel} onbeforeunload={warn} />
<svelte:head>
  <title>
    {(route.isEditor ? studio?.name : chats?.open.title) || "llama-chat"}
  </title>
</svelte:head>

{#if chats && studio && username !== null}
  <div class="page">
    <Announcements {board} />
    <div class="layout">
      <Sidebar
        {chats}
        {studio}
        {username}
        bind:open={menu}
        onlogout={leave}
        onmemory={hasMemory ? () => (remembering = true) : undefined}
        onannounce={isAdmin ? () => (announcing = true) : undefined}
        onprefer={isAdmin ? () => (preferring = true) : undefined}
      />
      {#if route.isEditor}
        <Editor {studio} onmenu={() => (menu = true)} />
      {:else}
        <Conversation
          {chats}
          {studio}
          onmenu={() => (menu = true)}
          onmemory={hasMemory ? () => (remembering = true) : undefined}
        />
      {/if}
    </div>
  </div>
  {#if remembering}
    <Memory {chats} onclose={() => (remembering = false)} />
  {/if}
  {#if announcing}
    <AnnouncementEditor
      onchange={() => board.refresh()}
      onclose={() => (announcing = false)}
    />
  {/if}
  {#if preferring}
    <PreferredModels {chats} onclose={() => (preferring = false)} />
  {/if}
{:else}
  <main>
    <div class="card">
      <h1>llama-chat</h1>
      {#if loading}
        <p role="status">Loading…</p>
      {:else}
        <Login {message} onlogin={load} />
      {/if}
    </div>
  </main>
{/if}

<style>
  .page {
    display: flex;
    flex-direction: column;
    height: 100dvh;
  }

  .layout {
    display: grid;
    flex: 1;
    grid-template-rows: minmax(0, 1fr);
    grid-template-columns: 17rem minmax(0, 1fr);
    min-height: 0;
  }

  @media (max-width: 48rem) {
    .layout {
      grid-template-columns: minmax(0, 1fr);
    }
  }

  main {
    display: grid;
    place-content: center;
    grid-template-columns: minmax(0, 24rem);
    min-height: 100dvh;
    padding: 1rem;
  }

  .card {
    display: grid;
    gap: 1rem;
    text-align: center;
  }

  h1,
  p {
    margin: 0;
  }

  h1 {
    font-size: 24px;
  }
</style>
