<script lang="ts">
  import Menu from "./Menu.svelte";
  import type { Chats } from "./chats.svelte";

  let { chats }: { chats: Chats } = $props();
  const chat = $derived(chats.open);
  const count = $derived(
    chats.skills.filter(({ name, usable }) => usable && isPinned(name)).length,
  );

  function isPinned(name: string): boolean {
    return chat.pinned.includes(name);
  }
</script>

<Menu
  name="Skills"
  icon="skills"
  {count}
  onopen={() => void chats.loadSkills()}
>
  <p>
    The model loads a skill when it needs it. Those that you switch on are
    always loaded in this conversation.
  </p>
  {#each chats.skills as { name, description, usable } (name)}
    <label title={description}>
      <input
        type="checkbox"
        checked={isPinned(name)}
        disabled={!usable && !isPinned(name)}
        aria-labelledby="skill-{name}"
        aria-describedby="about-{name}"
        onchange={(event) => void chat.pin(name, event.currentTarget.checked)}
      />
      <span class="name" id="skill-{name}">{name}</span>
      {#if !usable}
        <span class="missing">its tools are missing</span>
      {/if}
      <span class="description" id="about-{name}">{description}</span>
    </label>
  {/each}
</Menu>

<style>
  p {
    margin: 0 0 0.25rem;
    padding: 0.25rem;
    color: var(--ink-2);
    font-size: 13px;
  }

  label {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0 0.5rem;
    padding: 0.25rem;
    color: var(--ink);
    overflow-wrap: anywhere;
    cursor: pointer;
  }

  .name {
    font-weight: 600;
  }

  .missing,
  .description {
    color: var(--ink-2);
    font-size: 13px;
  }

  /* The rest is for the model. */
  .description {
    display: -webkit-box;
    flex-basis: 100%;
    margin-left: 1.35rem;
    overflow: hidden;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
  }

  input {
    flex: none;
    margin: 0;
    accent-color: var(--primary);
  }
</style>
