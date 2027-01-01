<script lang="ts">
  import Icon, { type IconName } from "../Icon.svelte";
  import Canvas from "./Canvas.svelte";
  import Hints from "./Hints.svelte";
  import Start from "./Start.svelte";
  import ToolOptions from "./ToolOptions.svelte";
  import Versions from "./Versions.svelte";
  import { hasTip, isMarking, MAX_TIP, type Tool } from "./drawing.svelte";
  import type { Studio } from "./studio.svelte";

  let { studio, onmenu }: { studio: Studio; onmenu: () => void } = $props();

  const drawing = $derived(studio.drawing);
  let canvas = $state<Canvas>();
  let dialog = $state<HTMLDialogElement>();

  const TOOLS: {
    tool: Tool;
    name: string;
    icon: IconName;
    key: string;
    hint: string;
  }[] = [
    {
      tool: "move",
      name: "Move",
      icon: "move",
      key: "h",
      hint: "Moves the picture around in the window. The space bar does the same with any tool.",
    },
    {
      tool: "mark",
      name: "Change with a model",
      icon: "magic",
      key: "m",
      hint: "Mark a part of the picture and describe what a model should make of it. Hold Ctrl, or press the button of a pen above the picture, to take away from the mark.",
    },
    {
      tool: "erase",
      name: "Magic eraser",
      icon: "magicEraser",
      key: "x",
      hint: "Mark something, and a model removes it and fills in the background. Mark its shadow too. Hold Ctrl, or press the button of a pen above the picture, to take away from the mark.",
    },
    {
      tool: "brush",
      name: "Brush",
      icon: "brush",
      key: "b",
      hint: "Paints with a color, which can let the picture through.",
    },
    {
      tool: "eraser",
      name: "Eraser",
      icon: "eraser",
      key: "e",
      hint: "Removes what is there, so that the picture becomes transparent.",
    },
    {
      tool: "blur",
      name: "Blur",
      icon: "blur",
      key: "u",
      hint: "Makes faces, names or number plates unrecognizable.",
    },
    {
      tool: "picker",
      name: "Color picker",
      icon: "picker",
      key: "i",
      hint: "Takes a color from the picture for the other tools.",
    },
    {
      tool: "line",
      name: "Line",
      icon: "line",
      key: "l",
      hint: "Draws a line. With Shift, it is straight.",
    },
    {
      tool: "arrow",
      name: "Arrow",
      icon: "arrow",
      key: "a",
      hint: "Draws an arrow that points to where you let go.",
    },
    {
      tool: "rectangle",
      name: "Rectangle",
      icon: "rectangle",
      key: "r",
      hint: "Draws a rectangle, empty or filled. With Shift, it is a square.",
    },
    {
      tool: "ellipse",
      name: "Ellipse",
      icon: "ellipse",
      key: "o",
      hint: "Draws an ellipse, empty or filled. With Shift, it is a circle.",
    },
    {
      tool: "text",
      name: "Text",
      icon: "text",
      key: "t",
      hint: "Click into the picture and type. The text can be changed and moved until you close the picture.",
    },
    {
      tool: "crop",
      name: "Crop",
      icon: "crop",
      key: "c",
      hint: "Cuts off the edges and keeps only the part that you choose.",
    },
    {
      tool: "resize",
      name: "Resize and turn",
      icon: "resize",
      key: "s",
      hint: "Changes the size in pixels, rotates or flips the picture.",
    },
    {
      tool: "adjust",
      name: "Adjust colors",
      icon: "adjust",
      key: "j",
      hint: "Changes brightness, contrast and saturation of the whole picture.",
    },
  ];

  const { change } = $derived(studio);
  const tools = $derived(
    TOOLS.filter(
      ({ tool }) =>
        !isMarking(tool) ||
        change.models(tool === "erase" ? "erase" : "edit").length > 0,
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
      drawing.deselect();
    } else if (drawing.selected && (key === "delete" || key === "backspace")) {
      event.preventDefault();
      drawing.removeLabel();
    } else if (
      drawing.selected &&
      key === "enter" &&
      // Enter presses a button that has the focus.
      !(event.target instanceof HTMLButtonElement)
    ) {
      event.preventDefault();
      drawing.type();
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
          data-hint="Takes back the last step."
          data-keys="Ctrl+Z"
          disabled={!(drawing.canUndo || drawing.hasTyped) || change.blocks}
          onclick={() => drawing.undo()}
        >
          <Icon name="undo" />
        </button>
        <button
          class="icon"
          aria-label="Redo"
          data-hint="Does again what was taken back."
          data-keys="Ctrl+Shift+Z"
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
          data-hint="Shows more of the picture, but smaller. The picture itself stays the same."
          onclick={() => canvas?.zoomBy(0.8)}
        >
          −
        </button>
        <span class="wide percent">{canvas?.percent() ?? 100} %</span>
        <button
          class="icon wide"
          aria-label="Zoom in"
          data-hint="Shows the picture larger. The picture itself stays the same."
          onclick={() => canvas?.zoomBy(1.25)}
        >
          +
        </button>
        <button
          class="icon"
          aria-label="Show all"
          data-hint="Fits the whole picture into the window."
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
          data-hint="Saves the picture as a file on this device."
          onclick={() => studio.download()}
        >
          <Icon name="download" />
        </button>
        <button
          class="save"
          data-hint="Stores a new version on the server. Older ones stay."
          data-keys="Ctrl+S"
          disabled={studio.busy || (!studio.changed && studio.id !== null)}
          onclick={() => studio.save()}
        >
          Save
        </button>
        <button
          class="save primary"
          data-hint="Saves the picture and attaches it to your next message."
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
    <div class={{ work: true, typing: drawing.typing !== null }}>
      <div class="tools" role="toolbar" aria-label="Tools">
        {#each tools as { tool, name, icon, key, hint } (tool)}
          <button
            class={{ icon: true, chosen: drawing.options.tool === tool }}
            aria-label={name}
            data-hint={hint}
            data-keys={key.toUpperCase()}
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

<Hints />

<dialog
  bind:this={dialog}
  class="card"
  aria-labelledby="unsaved-title"
  oncancel={() => studio.asking?.("stay")}
>
  <h2 id="unsaved-title">Save the changes?</h2>
  <p>“{studio.name}” has changes that are not saved.</p>
  <div class="buttons">
    <button
      data-hint="Goes back to the picture."
      onclick={() => studio.asking?.("stay")}
    >
      Cancel
    </button>
    <button
      data-hint="Leaves the picture without saving. The changes are lost."
      onclick={() => studio.asking?.("discard")}
    >
      Discard
    </button>
    <button
      class="primary"
      data-hint="Stores the changes as a new version, and then goes on."
      onclick={() => studio.asking?.("save")}
    >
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

    /* The keyboard takes most of the room. */
    .typing aside,
    .typing .tools {
      display: none;
    }

    /* Two rows, so that all of them can be seen. */
    .tools {
      display: grid;
      grid-template-columns: repeat(8, 1fr);
      order: 2;
      border-top: 1px solid var(--grid);
      border-right: 0;
    }

    .tools button {
      justify-self: center;
    }
  }
</style>
