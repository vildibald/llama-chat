<script lang="ts">
  import Document from "./Document.svelte";
  import Files from "./Files.svelte";
  import Spinner from "./Spinner.svelte";
  import ToolCall from "./ToolCall.svelte";
  import {
    answerText,
    isAsking,
    toolWork,
    type Entry,
    type PictureActions,
  } from "./items";
  import type { Decision } from "./api";
  import { copyCode } from "./copy";
  import { render } from "./markdown";

  interface Props {
    entry: Entry;
    answering: boolean;
    /** What the model does if it makes a picture, or an empty text. */
    work: string;
    /** Only for the last answer. */
    onagain?: (() => void) | undefined;
    actions: PictureActions;
    /** Answers a tool that asks whether it may run. */
    ondecide: (question: string, decision: Decision) => Promise<boolean>;
    /** Opens the notes. */
    onmemory?: (() => void) | undefined;
  }

  let { entry, answering, work, onagain, actions, ondecide, onmemory }: Props =
    $props();
  let copied = $state(false);
  /** Text comes bit by bit and tools have a wheel, which shows that something happens. */
  const isDone = $derived(
    entry.role === "assistant" &&
      (["text", "media"].includes(entry.parts.at(-1)?.kind ?? "") ||
        isAsking(entry.parts) ||
        entry.parts.some((part) => toolWork(part) !== "")),
  );

  async function copy(): Promise<void> {
    if (entry.role === "assistant") {
      await navigator.clipboard.writeText(answerText(entry.parts));
      copied = true;
      setTimeout(() => (copied = false), 1500);
    }
  }
</script>

{#if entry.role === "user"}
  <article class="user" aria-label="You">
    {#if entry.pictures.length > 0}
      <div class="pictures">
        {#each entry.pictures as { url, name, file } (url)}
          <div>
            <img src={url} alt={name} />
            {#if file}
              <button onclick={() => actions.use(file)}>Use</button>
              <button onclick={() => actions.edit(file)}>Edit</button>
            {/if}
          </div>
        {/each}
      </div>
    {/if}
    {#each entry.documents as file, index (index)}
      <Document {file} />
    {/each}
    {#if entry.text}<div class="text">{entry.text}</div>{/if}
  </article>
{:else}
  <article class="answer" aria-label="Answer" aria-busy={answering}>
    {#each entry.parts as part, index (index)}
      {#if part.kind === "text"}
        <!-- eslint-disable-next-line svelte/no-at-html-tags: markdown.ts makes it safe -->
        <div class="markdown" {@attach copyCode}>{@html render(part.text)}</div>
      {:else if part.kind === "reasoning"}
        <details>
          <summary>
            {answering && index === entry.parts.length - 1
              ? "Thinking…"
              : "Reasoning"}
          </summary>
          <div class="reasoning">{part.text}</div>
        </details>
      {:else if part.kind === "media"}
        <Files files={part.files} videos={part.videos} {actions} />
      {:else}
        <ToolCall {part} {actions} {ondecide} {onmemory} />
      {/if}
    {/each}
    {#if answering && !isDone && work}
      <p class="work" role="status"><Spinner /> {work}</p>
    {:else if answering && !isDone}
      <span class="waiting" role="status" aria-label="The model is working"
      ></span>
    {/if}
    {#if !answering}
      <div class="actions">
        {#if answerText(entry.parts)}
          <button onclick={copy}>{copied ? "Copied" : "Copy"}</button>
        {/if}
        {#if onagain}
          <button onclick={onagain}>Answer again</button>
        {/if}
      </div>
    {/if}
  </article>
{/if}

<style>
  .user {
    display: grid;
    gap: 0.5rem;
    justify-self: end;
    max-width: 85%;
    padding: 0.6rem 1rem;
    border-radius: 10px;
    background: var(--track);
  }

  .text {
    overflow-wrap: anywhere;
    white-space: pre-wrap;
  }

  .pictures {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem;
  }

  img {
    display: block;
    max-width: 100%;
    max-height: 12rem;
    border-radius: 6px;
  }

  .answer {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 0.75rem;
  }

  summary {
    width: fit-content;
    color: var(--ink-2);
    font-size: 13px;
    cursor: pointer;
  }

  .reasoning {
    margin-top: 0.5rem;
    padding-left: 0.75rem;
    border-left: 2px solid var(--grid);
    color: var(--ink-2);
    font-size: 14px;
    overflow-wrap: anywhere;
    white-space: pre-wrap;
  }

  .actions {
    display: flex;
    gap: 0.25rem;
  }

  .actions button,
  .pictures button {
    padding: 0.15rem 0.5rem;
    border-color: transparent;
    background: none;
    color: var(--ink-2);
    font-size: 13px;
  }

  .actions button:hover,
  .pictures button:hover {
    border-color: var(--axis);
    color: var(--ink);
  }

  .work {
    margin: 0;
    color: var(--ink-2);
  }

  .waiting {
    width: 0.6rem;
    height: 0.6rem;
    border-radius: 50%;
    background: var(--ink-2);
    animation: pulse 0.8s ease-in-out infinite alternate;
  }

  @keyframes pulse {
    to {
      opacity: 0.2;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .waiting {
      animation: none;
    }
  }
</style>
