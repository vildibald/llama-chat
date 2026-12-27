<script lang="ts">
  import { explain, getOptions, login } from "./api";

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
  {#if sso}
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
