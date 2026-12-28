<script lang="ts">
  import Icon from "./Icon.svelte";
  import type { Chat } from "./chats.svelte";

  let { chat }: { chat: Chat } = $props();
</script>

<ul aria-label="Attached pictures">
  {#each chat.attachments as attachment, index (attachment.url)}
    <li>
      <img src={attachment.url} alt={attachment.name} />
      <button
        type="button"
        class="icon"
        aria-label="Remove {attachment.name}"
        title="Remove"
        onclick={() => chat.detach(index)}
      >
        <Icon name="close" />
      </button>
    </li>
  {/each}
</ul>

<style>
  ul {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem;
    margin: 0;
    padding: 0.25rem 0.5rem;
    list-style: none;
  }

  li {
    position: relative;
  }

  img {
    display: block;
    width: 4.5rem;
    height: 4.5rem;
    border: 1px solid var(--grid);
    border-radius: 6px;
    object-fit: cover;
  }

  button {
    position: absolute;
    top: 0.2rem;
    right: 0.2rem;
    padding: 0.1rem;
    border-radius: 50%;
    background: var(--surface);
    color: var(--ink);
  }
</style>
