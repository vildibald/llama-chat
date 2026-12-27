<script lang="ts">
  import Login from "./Login.svelte";
  import {
    ApiError,
    explain,
    getModels,
    getUser,
    logout,
    type User,
  } from "./api";

  let user = $state<User | null>(null);
  let models = $state<string[]>([]);
  let message = $state(takeLoginError());
  let loading = $state(true);

  /** The server sends the browser back with this after a failed single sign-on. */
  function takeLoginError(): string {
    const code = new URLSearchParams(location.search).get("login_error");
    if (code === null) {
      return "";
    }
    history.replaceState(null, "", location.pathname);
    return explain(new ApiError(code));
  }

  async function load(): Promise<void> {
    try {
      user = await getUser();
      if (user) {
        message = "";
        models = await getModels();
      }
    } catch (error) {
      if (error instanceof ApiError && error.code === "not-logged-in") {
        user = null;
      }
      message = explain(error);
    } finally {
      loading = false;
    }
  }

  async function leave(): Promise<void> {
    try {
      await logout();
    } catch (error) {
      // The session has ended before, which is what the user wants.
      if (!(error instanceof ApiError && error.code === "not-logged-in")) {
        message = explain(error);
        return;
      }
    }
    user = null;
    models = [];
    message = "";
  }

  void load();
</script>

<main>
  <div class="card">
    <h1>llama-chat</h1>
    {#if loading}
      <p role="status">Loading…</p>
    {:else if user}
      <p>Logged in as <strong>{user.username}</strong>.</p>
      {#if message}
        <p role="alert">{message}</p>
      {/if}
      <h2>Models</h2>
      <ul>
        {#each models as model (model)}
          <li>{model}</li>
        {:else}
          <li>None</li>
        {/each}
      </ul>
      <button onclick={leave}>Log out</button>
    {:else}
      <Login {message} onlogin={load} />
    {/if}
  </div>
</main>

<style>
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
  h2,
  p,
  ul {
    margin: 0;
  }

  h1 {
    font-size: 24px;
  }

  h2 {
    color: var(--ink-2);
    font-size: 13px;
    font-weight: 600;
  }

  ul {
    padding: 0;
    list-style: none;
  }
</style>
