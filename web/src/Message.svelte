<script lang="ts">
  import Files from "./Files.svelte";
  import ToolCall from "./ToolCall.svelte";
  import type { FileInfo } from "./events";
  import { answerText, type Entry } from "./items";
  import { render } from "./markdown";

  interface Props {
    entry: Entry;
    answering: boolean;
    /** Only for the last answer. */
    onagain?: (() => void) | undefined;
    /** Attaches a picture to the next message. */
    onuse: (file: FileInfo) => void;
  }

  let { entry, answering, onagain, onuse }: Props = $props();
  let copied = $state(false);
  /** Text comes bit by bit, which shows that something happens. */
  const isDone = $derived(
    entry.role === "assistant" &&
      ["text", "media"].includes(entry.parts.at(-1)?.kind ?? ""),
  );

  async function copy(): Promise<void> {
    if (entry.role === "assistant") {
      await navigator.clipboard.writeText(answerText(entry.parts));
      copied = true;
      setTimeout(() => (copied = false), 1500);
    }
  }

  /** The buttons above code are part of the rendered text, so they cannot have listeners. */
  function copyCode(node: HTMLElement): () => void {
    const listener = (event: MouseEvent): void => {
      const button = event.target;
      if (button instanceof HTMLElement && "copy" in button.dataset) {
        const code = button.closest(".code")?.querySelector("code");
        void navigator.clipboard
          .writeText(code?.textContent ?? "")
          .then(() => (button.textContent = "Copied"));
        setTimeout(() => (button.textContent = "Copy"), 1500);
      }
    };
    node.addEventListener("click", listener);
    return () => node.removeEventListener("click", listener);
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
              <button onclick={() => onuse(file)}>Use</button>
            {/if}
          </div>
        {/each}
      </div>
    {/if}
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
        <Files files={part.files} videos={part.videos} {onuse} />
      {:else}
        <ToolCall {part} {onuse} />
      {/if}
    {/each}
    {#if answering && !isDone}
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

  .pictures + .text {
    margin-top: 0.5rem;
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
