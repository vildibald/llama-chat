<script lang="ts">
  import Files from "./Files.svelte";
  import Spinner from "./Spinner.svelte";
  import type { Decision } from "./api";
  import type { Question } from "./events";
  import {
    browsed,
    noted,
    readArguments,
    toolWork,
    type PictureActions,
    type ToolPart,
  } from "./items";

  interface Props {
    part: ToolPart;
    actions: PictureActions;
    /** Answers the question of the tool. False if that did not work. */
    ondecide: (question: string, decision: Decision) => Promise<boolean>;
    /** Opens the notes. */
    onmemory?: (() => void) | undefined;
  }

  let { part, actions, ondecide, onmemory }: Props = $props();
  /** The question that has its answer already. */
  let decided = $state("");

  async function decide(id: string, decision: Decision): Promise<void> {
    decided = id;
    if (!(await ondecide(id, decision))) {
      decided = "";
    }
  }

  const progress = $derived(
    part.question
      ? "waits for you"
      : part.output === null
        ? "running…"
        : part.failed
          ? "failed"
          : "done",
  );
  const work = $derived(toolWork(part));
  const note = $derived(noted(part));
  const web = $derived(browsed(part));
  const input = $derived(pretty(part.arguments));
  const output = $derived(pretty(part.output ?? ""));

  /** The name of the skill that the call loads. */
  const skill = $derived(
    part.name === "skills__load" ? loaded(part.arguments) : null,
  );

  /** The server gives its tools names such as `docs__create`. */
  const name = $derived(
    skill === null ? part.name.replace("__", " › ") : `Skill: ${skill}`,
  );

  function loaded(text: string): string | null {
    try {
      const { name } = JSON.parse(text) as { name?: unknown };
      return typeof name === "string" ? name : null;
    } catch {
      return null;
    }
  }

  function pretty(text: string): string {
    try {
      return JSON.stringify(JSON.parse(text), null, 2);
    } catch {
      return text;
    }
  }
</script>

{#snippet ask({ id, computer, tool, whole_answer }: Question)}
  <div class="question" role="group" aria-label="Permission for {tool}">
    <p>
      The model wants to use <strong>{tool}</strong> on your computer
      <strong>{computer}</strong>:
    </p>
    {#each readArguments(part.arguments) as { name, text }, index (index)}
      <div>
        {#if name}<span class="name">{name}</span>{/if}
        <pre>{text}</pre>
      </div>
    {:else}
      <p class="hint">Without arguments.</p>
    {/each}
    <div class="buttons">
      <button
        class="primary"
        disabled={decided === id}
        onclick={() => decide(id, "once")}
      >
        {whole_answer ? "Allow for this answer" : "Allow once"}
      </button>
      <button disabled={decided === id} onclick={() => decide(id, "always")}>
        Always allow
      </button>
      <button disabled={decided === id} onclick={() => decide(id, "deny")}>
        Deny
      </button>
    </div>
    {#if whole_answer}
      <p class="hint">
        Until the answer ends, the model sees the screen and uses the mouse and
        the keyboard, with everything that you are logged in to.
      </p>
    {/if}
    <p class="hint">
      It runs with your rights. “Always allow” is for this tool in all
      conversations, with any arguments.
    </p>
  </div>
{/snippet}

{#if part.question}
  {@render ask(part.question)}
{/if}
<details>
  <summary>
    <span class="name">{name}</span>
    <span class={{ failed: part.failed }}>{progress}</span>
  </summary>
  <h3>Arguments</h3>
  <pre>{input}</pre>
  {#if part.output !== null}
    <h3>Result</h3>
    <pre>{output}</pre>
  {/if}
</details>
{#if note}
  <p class="note">
    Noted: {note}
    {#if onmemory}<button onclick={onmemory}>All notes</button>{/if}
  </p>
{/if}
{#if web}
  <div class="web">
    {#if web.words}
      <p>Searched the web for “{web.words}”</p>
    {/if}
    {#if web.pages.length > 0}
      <ul aria-label={web.words ? "Found pages" : "Read page"}>
        {#each web.pages as { title, url, host }, index (index)}
          <li>
            <a href={url} target="_blank" rel="noopener noreferrer" title={url}>
              <span class="host">{host}</span>
              {title}
            </a>
          </li>
        {/each}
      </ul>
    {/if}
  </div>
{/if}
{#if work}
  <p role="status"><Spinner /> {work}</p>
{/if}
<Files files={part.files} videos={part.videos} {actions} />
{#if part.model}
  <p class="model">Made with {part.model}</p>
{/if}

<style>
  details {
    padding: 0.5rem 0.75rem;
    border: 1px solid var(--border);
    border-radius: 6px;
    background: var(--surface);
  }

  summary {
    color: var(--ink-2);
    font-size: 13px;
    cursor: pointer;
  }

  .name {
    margin-right: 0.5rem;
    color: var(--ink);
    font-family: ui-monospace, monospace;
  }

  .failed {
    color: var(--critical);
  }

  .question {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 0.75rem;
    padding: 0.75rem;
    border: 1px solid var(--accent);
    border-radius: 10px;
    background: var(--surface);
    overflow-wrap: anywhere;
  }

  .question p {
    color: var(--ink);
  }

  .question .name {
    color: var(--ink-2);
    font-size: 13px;
  }

  .question .hint {
    color: var(--ink-2);
    font-size: 13px;
  }

  .question pre {
    /* Nothing that the user allows may be out of sight. */
    max-height: none;
    padding: 0.5rem;
    border-radius: 6px;
    background: var(--plane);
  }

  .buttons {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem;
  }

  p {
    margin: 0;
    color: var(--ink-2);
  }

  .note {
    font-size: 13px;
    overflow-wrap: anywhere;
  }

  .note button {
    margin-left: 0.25rem;
    padding: 0.1rem 0.5rem;
    font-size: 13px;
  }

  .web {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 0.35rem;
    font-size: 13px;
  }

  .web p {
    overflow-wrap: anywhere;
  }

  .web ul {
    display: flex;
    flex-wrap: wrap;
    gap: 0.35rem;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .web li {
    max-width: min(100%, 20rem);
  }

  .web a {
    display: block;
    padding: 0.2rem 0.6rem;
    overflow: hidden;
    border: 1px solid var(--border);
    border-radius: 999px;
    background: var(--surface);
    color: var(--ink-2);
    text-decoration: none;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .web a:hover {
    border-color: var(--accent);
    color: var(--ink);
  }

  .web .host {
    margin-right: 0.25rem;
    color: var(--ink);
    font-weight: 600;
  }

  .model {
    font-size: 13px;
    overflow-wrap: anywhere;
  }

  h3 {
    margin: 0.75rem 0 0.25rem;
    color: var(--ink-2);
    font-size: 13px;
    font-weight: 600;
  }

  pre {
    max-height: 20rem;
    margin: 0;
    overflow: auto;
    font-size: 13px;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
</style>
