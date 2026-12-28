<script lang="ts">
  import Icon, { type IconName } from "../Icon.svelte";
  import Canvas from "./Canvas.svelte";
  import Start from "./Start.svelte";
  import ToolOptions from "./ToolOptions.svelte";
  import Versions from "./Versions.svelte";
  import { hasTip, MAX_TIP, type Tool } from "./drawing.svelte";
  import type { Studio } from "./studio.svelte";

  let { studio, onmenu }: { studio: Studio; onmenu: () => void } = $props();

  const drawing = $derived(studio.drawing);
  let canvas = $state<Canvas>();
  let dialog = $state<HTMLDialogElement>();

  const TOOLS: { tool: Tool; name: string; icon: IconName; key: string }[] = [
    { tool: "move", name: "Move", icon: "move", key: "h" },
    { tool: "mark", name: "Change with a model", icon: "magic", key: "m" },
    { tool: "brush", name: "Brush", icon: "brush", key: "b" },
    { tool: "eraser", name: "Eraser", icon: "eraser", key: "e" },
    { tool: "blur", name: "Blur", icon: "blur", key: "u" },
    { tool: "picker", name: "Color picker", icon: "picker", key: "i" },
    { tool: "line", name: "Line", icon: "line", key: "l" },
    { tool: "arrow", name: "Arrow", icon: "arrow", key: "a" },
    { tool: "rectangle", name: "Rectangle", icon: "rectangle", key: "r" },
    { tool: "ellipse", name: "Ellipse", icon: "ellipse", key: "o" },
    { tool: "text", name: "Text", icon: "text", key: "t" },
    { tool: "crop", name: "Crop", icon: "crop", key: "c" },
    { tool: "resize", name: "Resize and turn", icon: "resize", key: "s" },
    { tool: "adjust", name: "Adjust colors", icon: "adjust", key: "j" },
  ];

  const { change } = $derived(studio);
  const tools = $derived(
    TOOLS.filter(
      ({ tool }) => tool !== "mark" || change.models("edit").length > 0,
    ),
  );

  $effect(() => {
    if (studio.asking) {
      dialog?.showModal();
    } else {
      dialog?.close();
    }
  });

  function openFirst(files: Iterable<File>): void {
    const [file] = files;
    if (file) {
      void studio.edit(async () => file, file.name);
    }
  }

  function press(event: KeyboardEvent): void {
    if (!drawing || studio.asking) {
      return;
    }
    const key = event.key.toLowerCase();
    const isTyping =
      event.target instanceof Element &&
      event.target.matches(
        "textarea, input:not([type=range], [type=checkbox])",
      );
    if ((event.ctrlKey || event.metaKey) && !event.altKey) {
      if (key === "s") {
        event.preventDefault();
        void studio.save();
      } else if (!isTyping && !change.blocks && (key === "z" || key === "y")) {
        event.preventDefault();
        if (key === "y" || event.shiftKey) {
          drawing.redo();
        } else {
          drawing.undo();
        }
      }
      return;
    }
    if (isTyping || event.altKey || change.blocks) {
      return;
    }
    const { options } = drawing;
    if (key === "escape") {
      drawing.cancel();
      drawing.discard();
    } else if ((key === "[" || key === "]") && hasTip(options.tool)) {
      const next = options.tip * (key === "]" ? 1.25 : 0.8);
      const step = key === "]" ? Math.ceil(next) : Math.floor(next);
      options.tip = Math.min(MAX_TIP, Math.max(1, step));
    } else {
      const found = tools.find((entry) => entry.key === key);
      if (found && found.tool !== options.tool) {
        drawing.choose(found.tool);
      }
    }
  }

  function paste(event: ClipboardEvent): void {
    const files = event.clipboardData?.files ?? [];
    if (files.length > 0) {
      event.preventDefault();
      openFirst(files);
    }
  }
</script>

<svelte:window
  onkeydown={press}
  onpaste={paste}
  ondragover={(event) => {
    // Without this, the browser opens the file.
    if (event.dataTransfer?.types.includes("Files")) {
      event.preventDefault();
    }
  }}
  ondrop={(event) => {
    if (event.dataTransfer?.types.includes("Files")) {
      event.preventDefault();
      openFirst(event.dataTransfer.files);
    }
  }}
/>

<main>
  <header>
    <button class="icon menu" aria-label="Pictures" onclick={onmenu}>
      <Icon name="menu" />
    </button>
    <h1>{studio.name || "Editor"}</h1>
    {#if drawing}
      <div class="group">
        <button
          class="icon"
          aria-label="Undo"
          title="Undo (Ctrl+Z)"
          disabled={!drawing.canUndo || change.blocks}
          onclick={() => drawing.undo()}
        >
          <Icon name="undo" />
        </button>
        <button
          class="icon"
          aria-label="Redo"
          title="Redo (Ctrl+Shift+Z)"
          disabled={!drawing.canRedo || change.blocks}
          onclick={() => drawing.redo()}
        >
          <Icon name="redo" />
        </button>
      </div>
      <div class="group">
        <button
          class="icon wide"
          aria-label="Zoom out"
          title="Zoom out"
          onclick={() => canvas?.zoomBy(0.8)}
        >
          −
        </button>
        <span class="wide percent">{canvas?.percent() ?? 100} %</span>
        <button
          class="icon wide"
          aria-label="Zoom in"
          title="Zoom in"
          onclick={() => canvas?.zoomBy(1.25)}
        >
          +
        </button>
        <button
          class="icon"
          aria-label="Show all"
          title="Show all"
          onclick={() => canvas?.showAll()}
        >
          <Icon name="fit" />
        </button>
      </div>
      <div class="group">
        <Versions {studio} />
        <button
          class="icon"
          aria-label="Download"
          title="Download"
          onclick={() => studio.download()}
        >
          <Icon name="download" />
        </button>
        <button
          class="save"
          disabled={studio.busy || (!studio.changed && studio.id !== null)}
          onclick={() => studio.save()}
        >
          Save
        </button>
        <button
          class="save primary"
          disabled={studio.busy}
          onclick={() => studio.send()}
        >
          Send to chat
        </button>
      </div>
    {/if}
  </header>
  {#if studio.problem}
    <p role="alert">{studio.problem}</p>
  {:else if studio.note}
    <p class="note" role="status">{studio.note}</p>
  {/if}
  {#if drawing}
    <div class="work">
      <div class="tools" role="toolbar" aria-label="Tools">
        {#each tools as { tool, name, icon, key } (tool)}
          <button
            class={{ icon: true, chosen: drawing.options.tool === tool }}
            aria-label={name}
            title="{name} ({key.toUpperCase()})"
            aria-pressed={drawing.options.tool === tool}
            disabled={change.blocks}
            onclick={() => drawing.choose(tool)}
          >
            <Icon name={icon} />
          </button>
        {/each}
      </div>
      <Canvas bind:this={canvas} {drawing} {change} />
      <aside><ToolOptions {drawing} {studio} /></aside>
    </div>
  {:else if studio.busy}
    <p class="note" role="status">Loading…</p>
  {:else}
    <Start {studio} onfile={openFirst} />
  {/if}
</main>

<dialog
  bind:this={dialog}
  class="card"
  aria-labelledby="unsaved-title"
  oncancel={() => studio.asking?.("stay")}
>
  <h2 id="unsaved-title">Save the changes?</h2>
  <p>“{studio.name}” has changes that are not saved.</p>
  <div class="buttons">
    <button onclick={() => studio.asking?.("stay")}>Cancel</button>
    <button onclick={() => studio.asking?.("discard")}>Discard</button>
    <button class="primary" onclick={() => studio.asking?.("save")}>
      Save
    </button>
  </div>
</dialog>

<style>
  main {
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
  }

  header {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.35rem 1rem;
    padding: 0.45rem 1rem;
    border-bottom: 1px solid var(--grid);
  }

  h1 {
    flex: 1;
    min-width: 5rem;
    margin: 0;
    overflow: hidden;
    font-size: 15px;
    font-weight: 600;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .menu {
    display: none;
  }

  .group {
    display: flex;
    align-items: center;
    gap: 0.25rem;
  }

  .percent {
    min-width: 3.25rem;
    color: var(--ink-2);
    font-size: 13px;
    text-align: center;
  }

  .save {
    padding: 0.3rem 0.75rem;
    white-space: nowrap;
  }

  .note {
    margin: 0;
    padding: 0.5rem 1rem;
    color: var(--ink-2);
  }

  main > :global(.start) {
    margin: auto;
  }

  .work {
    display: grid;
    flex: 1;
    grid-template-rows: minmax(0, 1fr);
    grid-template-columns: auto minmax(0, 1fr) 14rem;
    min-height: 0;
  }

  .tools {
    display: flex;
    flex-direction: column;
    gap: 0.15rem;
    padding: 0.5rem;
    overflow: auto;
    border-right: 1px solid var(--grid);
    background: var(--surface);
  }

  .chosen {
    background: var(--track);
    color: var(--ink);
  }

  aside {
    padding: 0.75rem;
    overflow-y: auto;
    border-left: 1px solid var(--grid);
    background: var(--surface);
  }

  dialog {
    width: min(24rem, calc(100vw - 2rem));
    color: var(--ink);
  }

  dialog::backdrop {
    background: rgb(0 0 0 / 40%);
  }

  h2,
  dialog p {
    margin: 0 0 1rem;
    overflow-wrap: anywhere;
  }

  h2 {
    font-size: 17px;
  }

  .buttons {
    display: flex;
    justify-content: end;
    gap: 0.5rem;
  }

  .buttons button {
    width: auto;
  }

  @media (max-width: 48rem) {
    .menu {
      display: block;
    }

    .wide {
      display: none;
    }

    header {
      gap: 0.25rem 0.5rem;
      padding: 0.4rem 0.6rem;
    }

    .work {
      grid-template-rows: minmax(0, 1fr) auto auto;
      grid-template-columns: minmax(0, 1fr);
    }

    aside {
      order: 1;
      max-height: 11rem;
      border-top: 1px solid var(--grid);
      border-left: 0;
    }

    /* Two rows, so that all of them can be seen. */
    .tools {
      display: grid;
      grid-template-columns: repeat(7, 1fr);
      order: 2;
      border-top: 1px solid var(--grid);
      border-right: 0;
    }

    .tools button {
      justify-self: center;
    }
  }
</style>
