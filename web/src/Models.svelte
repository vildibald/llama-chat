<script lang="ts">
  import Menu from "./Menu.svelte";
  import type { Chats } from "./chats.svelte";
  import {
    chatModels,
    efforts,
    imageModels,
    videoModels,
    type Choice,
  } from "./models";

  let { chats }: { chats: Chats } = $props();
  const chat = $derived(chats.open);

  interface Section {
    title: string;
    chosen: string;
    choices: Choice[];
    choose: (name: string) => Promise<void>;
  }

  const levels = $derived(efforts(chats.models, chat.model));
  /** Empty if the model does not have the chosen one. The server then takes the default too. */
  const effort = $derived(
    levels.some(({ id }) => id === chat.effort) ? chat.effort : "",
  );

  const sections = $derived.by((): Section[] => {
    const { image, video } = chat.toolModels;
    const forTools: Section[] = [
      {
        title: "Image model",
        chosen: image,
        choices: imageModels(chats.models),
        choose: (name) => chat.setToolModel("image", name),
      },
      {
        title: "Video model",
        chosen: video,
        choices: videoModels(chats.models),
        choose: (name) => chat.setToolModel("video", name),
      },
    ];
    return [
      {
        title: "Chat model",
        chosen: chat.model,
        choices: chatModels(chats.models).map((id) => ({ id, note: "" })),
        choose: (name) => chat.setModel(name),
      },
      ...(levels.length > 0
        ? [
            {
              title: "Effort",
              chosen: effort,
              choices: levels,
              choose: (name: string) => chat.setEffort(name),
            },
          ]
        : []),
      ...forTools
        .filter(({ choices, chosen }) => choices.length > 1 || chosen)
        .map((section) => ({
          ...section,
          choices: [
            { id: "", note: "the chat model chooses" },
            ...section.choices,
          ],
        })),
    ];
  });

  /** With the model of an old conversation, which can be gone. */
  const withChosen = ({ choices, chosen }: Section): Choice[] =>
    !chosen || choices.some(({ id }) => id === chosen)
      ? choices
      : [{ id: chosen, note: "not available" }, ...choices];
</script>

<Menu
  name="Models"
  text={(chat.model || "No model") + (effort && ` · ${effort}`)}
  label={(chat.model || "none") + (effort && `, effort ${effort}`)}
  disabled={chat.answering}
>
  {#each sections as section (section.title)}
    <fieldset>
      <legend>{section.title}</legend>
      {#each withChosen(section) as { id, note } (id)}
        <label>
          <input
            type="radio"
            name={section.title}
            value={id}
            checked={section.chosen === id}
            onchange={() => void section.choose(id)}
          />
          <span>{id || "Automatic"}</span>
          {#if note}<span class="note">{note}</span>{/if}
        </label>
      {/each}
    </fieldset>
  {/each}
</Menu>

<style>
  fieldset {
    min-width: 0;
    margin: 0;
    padding: 0;
    border: 0;
  }

  fieldset + fieldset {
    margin-top: 0.5rem;
    padding-top: 0.5rem;
    border-top: 1px solid var(--grid);
  }

  legend {
    float: left;
    width: 100%;
    padding: 0.25rem;
    color: var(--ink-2);
    font-size: 13px;
    font-weight: 600;
  }

  label {
    display: flex;
    flex-wrap: wrap;
    clear: both;
    align-items: center;
    gap: 0 0.5rem;
    padding: 0.25rem;
    color: var(--ink);
    overflow-wrap: anywhere;
    cursor: pointer;
  }

  .note {
    color: var(--ink-2);
    font-size: 13px;
  }

  input {
    flex: none;
    margin: 0;
    accent-color: var(--primary);
  }
</style>
