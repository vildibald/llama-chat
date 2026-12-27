<script lang="ts">
  async function checkServer(): Promise<void> {
    const response = await fetch("/healthz");
    if (!response.ok) {
      throw new Error(`HTTP ${response.status}`);
    }
  }
</script>

<main>
  <h1>llama-chat</h1>
  <p role="status">
    {#await checkServer()}
      Checking the server…
    {:then}
      The server is running.
    {:catch}
      The server does not answer.
    {/await}
  </p>
</main>

<style>
  main {
    display: grid;
    place-content: center;
    min-height: 100dvh;
    text-align: center;
  }
</style>
