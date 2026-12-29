<script lang="ts">
  import type { Command } from "./commands";

  interface Props {
    id: string;
    commands: Command[];
    /** The index of the one that Enter chooses. */
    active: number;
    onchoose: (command: Command) => void;
  }

  let { id, commands, active, onchoose }: Props = $props();
</script>

<!-- The keys are those of the message box, which keeps the focus. -->
<ul {id} role="listbox" aria-label="Commands">
  {#each commands as command, index (command.name)}
    <!-- svelte-ignore a11y_click_events_have_key_events -->
    <li
      id="{id}-{index}"
      role="option"
      aria-selected={index === active}
      onmousedown={(event) => event.preventDefault()}
      onclick={() => onchoose(command)}
      {@attach (element) => {
        if (index === active) {
          element.scrollIntoView({ block: "nearest" });
        }
      }}
    >
      <span class="name">/{command.name}</span>
      <span class="description">{command.description}</span>
    </li>
  {/each}
</ul>

<style>
  ul {
    position: absolute;
    bottom: calc(100% + 0.5rem);
    left: 0;
    z-index: 1;
    width: min(30rem, 100%);
    max-height: min(20rem, 40dvh);
    margin: 0;
    padding: 0.5rem;
    overflow-y: auto;
    border: 1px solid var(--axis);
    border-radius: 10px;
    background: var(--surface);
    list-style: none;
  }

  li {
    display: flex;
    gap: 0.75rem;
    padding: 0.4rem 0.5rem;
    border-radius: 6px;
    cursor: pointer;
  }

  li:hover,
  [aria-selected="true"] {
    background: var(--track);
  }

  .name {
    flex: none;
    max-width: 60%;
    color: var(--ink);
    font-weight: 600;
    overflow-wrap: anywhere;
  }

  /* Those of skills are long, because they are for the model. */
  .description {
    overflow: hidden;
    color: var(--ink-2);
    font-size: 13px;
    line-height: 1.7;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>
