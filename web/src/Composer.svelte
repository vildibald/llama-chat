<script lang="ts">
  import Icon from "./Icon.svelte";
  import Tools from "./Tools.svelte";
  import type { Chats } from "./chats.svelte";

  interface Props {
    chats: Chats;
    onsend: () => void;
  }

  let { chats, onsend }: Props = $props();
  const chat = $derived(chats.open);
  const models = $derived(chats.models);
  let input = $state<HTMLTextAreaElement>();
  /** The model of an old conversation can be gone. */
  const isKnown = $derived(models.includes(chat.model));

  // A phone would show its keyboard, which hides half of the conversation.
  $effect(() => {
    void chat;
    if (matchMedia("(hover: hover)").matches) {
      input?.focus();
    }
  });

  function press(event: KeyboardEvent): void {
    // While an input method composes a character, Enter only accepts it.
    if (event.key === "Enter" && !event.shiftKey && !event.isComposing) {
      event.preventDefault();
      submit();
    }
  }

  function submit(): void {
    if (!chat.answering && chat.draft.trim() && chat.model) {
      onsend();
    }
  }
</script>

<form
  onsubmit={(event) => {
    event.preventDefault();
    submit();
  }}
>
  <div class="box">
    <textarea
      bind:this={input}
      bind:value={chat.draft}
      onkeydown={press}
      rows="1"
      placeholder="Write a message"
      aria-label="Message"></textarea>
    <div class="row">
      <select
        aria-label="Model"
        disabled={chat.answering}
        value={chat.model}
        onchange={(event) => chat.setModel(event.currentTarget.value)}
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
          disabled={!chat.draft.trim() || !chat.model}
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
    /* The list of the tools lies above it. */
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
