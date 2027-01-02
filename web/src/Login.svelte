<script lang="ts">
  import { explain, explainCode, fetchLogin, getOptions, login } from "./api";
  import * as desktop from "./desktop";

  interface Props {
    /** Why the last login or session ended. */
    message: string;
    onlogin: () => void;
  }

  let { message, onlogin }: Props = $props();
  let username = $state("");
  let password = $state("");
  let failure = $state("");
  let busy = $state(false);
  /** Whether the user logs in with their browser. */
  let waiting = $state(false);

  /** The app has no passkeys, so their own browser logs in for it. */
  async function useBrowser(): Promise<void> {
    waiting = true;
    failure = "";
    try {
      await fetchLogin(await desktop.loginWithBrowser());
      onlogin();
    } catch (error) {
      // A newer attempt goes on.
      if (error === "cancelled-login") {
        return;
      }
      failure = typeof error === "string" ? explainCode(error) : explain(error);
    }
    waiting = false;
  }

  async function submit(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    busy = true;
    try {
      await login(username, password);
      onlogin();
    } catch (error) {
      failure = explain(error);
      password = "";
    } finally {
      busy = false;
    }
  }
</script>

{#if failure || message}
  <p role="alert">{failure || message}</p>
{/if}

{#await getOptions() then { sso }}
  {#if sso && desktop.isDesktop}
    <button class="primary" onclick={useBrowser}>{sso}</button>
    {#if waiting}
      <p role="status">Log in with your browser, which has just opened.</p>
    {/if}
  {:else if sso}
    <a class="button primary" href="/auth/oidc/login">{sso}</a>
  {:else}
    <form onsubmit={submit}>
      <label>
        Username
        <input
          bind:value={username}
          name="username"
          autocomplete="username"
          required
        />
      </label>
      <label>
        Password
        <input
          bind:value={password}
          name="password"
          type="password"
          autocomplete="current-password"
          required
        />
      </label>
      <button class="primary" disabled={busy}>Log in</button>
    </form>
  {/if}
{:catch}
  <p role="alert">The server does not answer.</p>
{/await}
{#if desktop.isDesktop}
  <button onclick={() => void desktop.changeServer()}>
    Use another llama-chat
  </button>
{/if}

<style>
  form {
    display: grid;
    gap: 1rem;
  }

  label {
    display: grid;
    gap: 0.25rem;
    text-align: start;
  }
</style>
