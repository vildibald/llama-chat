<script lang="ts">
  import Icon from "../Icon.svelte";
  import { readCode, toCode } from "./colors";
  import { hasTip, isShape, MAX_TIP, type Drawing } from "./drawing.svelte";
  import ChangeOptions from "./ChangeOptions.svelte";
  import { MAX_SIDE } from "./change.svelte";
  import type { Studio } from "./studio.svelte";

  let { drawing, studio }: { drawing: Drawing; studio: Studio } = $props();

  const { options } = $derived(drawing);
  const { tool } = $derived(options);
  const hasColor = $derived(
    ["brush", "picker", "text"].includes(tool) || isShape(tool),
  );

  let width = $state(1);
  let height = $state(1);
  let isLocked = $state(true);

  $effect(() => {
    ({ width, height } = drawing.size);
  });

  // The text shows every change at once.
  $effect(() => {
    void [options.text, options.textSize, options.color, options.opacity];
    drawing.showText();
  });

  function setWidth(value: number): void {
    width = value;
    if (isLocked) {
      height = Math.max(
        1,
        Math.round((value * drawing.size.height) / drawing.size.width),
      );
    }
  }

  function setHeight(value: number): void {
    height = value;
    if (isLocked) {
      width = Math.max(
        1,
        Math.round((value * drawing.size.width) / drawing.size.height),
      );
    }
  }

  const isSide = (side: number): boolean =>
    Number.isInteger(side) && side >= 1 && side <= MAX_SIDE;

  function setCode(event: Event & { currentTarget: HTMLInputElement }): void {
    const read = readCode(event.currentTarget.value);
    if (read) {
      Object.assign(options, read);
    }
    event.currentTarget.value = toCode(options.color, options.opacity);
  }

  const percent = (value: number): string => `${Math.round(value * 100)} %`;
</script>

<!-- Small sizes need smaller steps, so the slider has the logarithm. -->
{#snippet size(label: string, key: "tip" | "line" | "textSize", most: number)}
  <label>
    <span>{label} <b>{options[key]} px</b></span>
    <input
      type="range"
      min="0"
      max="1"
      step="0.005"
      aria-valuetext="{options[key]} pixels"
      value={Math.log(options[key]) / Math.log(most)}
      oninput={(event) =>
        (options[key] = Math.max(
          1,
          Math.round(most ** event.currentTarget.valueAsNumber),
        ))}
    />
  </label>
{/snippet}

{#snippet share(
  label: string,
  key: "opacity" | "erasing" | "softness",
  least: number,
)}
  <label>
    <span>{label} <b>{percent(options[key])}</b></span>
    <input
      type="range"
      min={least}
      max="1"
      step="0.01"
      bind:value={options[key]}
    />
  </label>
{/snippet}

{#snippet tone(label: string, key: "brightness" | "contrast" | "saturation")}
  <label>
    <span>{label} <b>{percent(drawing.adjustment[key])}</b></span>
    <input
      type="range"
      min="0"
      max="2"
      step="0.01"
      bind:value={drawing.adjustment[key]}
    />
  </label>
{/snippet}

<div class="options" role="group" aria-label="Options">
  {#if hasColor}
    <div class="color">
      <label class="swatch">
        <span style:background={toCode(options.color, options.opacity)}></span>
        <input
          type="color"
          aria-label="Color"
          data-hint="Chooses the color for drawing."
          bind:value={options.color}
        />
      </label>
      <input
        class="code"
        aria-label="Color code"
        spellcheck="false"
        maxlength="9"
        value={toCode(options.color, options.opacity)}
        onchange={setCode}
      />
    </div>
  {/if}
  {#if hasColor}
    {@render share("Opacity", "opacity", 0.01)}
  {:else if tool === "eraser"}
    {@render share("Opacity", "erasing", 0.01)}
  {/if}
  {#if hasTip(tool) && !studio.change.blocks}
    {@render size("Size", "tip", MAX_TIP)}
  {/if}
  {#if tool === "mark"}
    <ChangeOptions {drawing} {studio} />
  {:else if hasTip(tool)}
    {@render share("Soft edge", "softness", 0)}
  {/if}
  {#if tool === "blur"}
    <label>
      <span>Strength <b>{options.strength} px</b></span>
      <input
        type="range"
        min="4"
        max="128"
        step="4"
        bind:value={options.strength}
      />
    </label>
    <p>Everything that is smaller than this cannot be recognized any more.</p>
  {:else if isShape(tool)}
    {@render size("Width", "line", 200)}
    {#if tool === "rectangle" || tool === "ellipse"}
      <label class="check">
        <input type="checkbox" bind:checked={options.filled} /> Filled
      </label>
    {/if}
    <p>Hold Shift for straight lines, squares and circles.</p>
  {:else if tool === "text"}
    <label>
      <span>Text</span>
      <textarea rows="2" bind:value={options.text}></textarea>
    </label>
    {@render size("Size", "textSize", 800)}
    {#if drawing.textAt}
      <div class="buttons">
        <button
          data-hint="Takes the text away again."
          onclick={() => drawing.discard()}
        >
          Cancel
        </button>
        <button
          class="primary"
          data-hint="Fixes the text on the picture. After that, it cannot be moved."
          onclick={() => drawing.placeText()}
        >
          Place
        </button>
      </div>
    {:else}
      <p>
        {options.text.trim()
          ? "Click into the picture."
          : "Write something, then click into the picture."}
      </p>
    {/if}
  {:else if tool === "picker"}
    <p>Click into the picture to take its color.</p>
  {:else if tool === "crop" && drawing.crop}
    <p>{drawing.crop.width} × {drawing.crop.height} px</p>
    <div class="buttons">
      <button
        data-hint="Chooses the whole picture again."
        onclick={() => drawing.discard()}
      >
        Reset
      </button>
      <button
        class="primary"
        data-hint="Cuts off everything that is dark."
        onclick={() => drawing.applyCrop()}
      >
        Crop
      </button>
    </div>
  {:else if tool === "resize"}
    <form
      onsubmit={(event) => {
        event.preventDefault();
        drawing.resize({ width, height });
      }}
    >
      <div class="sides">
        <label>
          <span>Width</span>
          <input
            type="number"
            min="1"
            max={MAX_SIDE}
            value={width}
            oninput={(event) => setWidth(event.currentTarget.valueAsNumber)}
          />
        </label>
        <label>
          <span>Height</span>
          <input
            type="number"
            min="1"
            max={MAX_SIDE}
            value={height}
            oninput={(event) => setHeight(event.currentTarget.valueAsNumber)}
          />
        </label>
      </div>
      <label class="check">
        <input type="checkbox" bind:checked={isLocked} /> Keep proportions
      </label>
      <button
        class="primary"
        data-hint="Changes the picture to this size."
        disabled={!isSide(width) || !isSide(height)}
      >
        Resize
      </button>
    </form>
    <div class="turns">
      <button
        class="icon"
        aria-label="Rotate"
        data-hint="Turns the picture by 90° to the right."
        onclick={() => drawing.rotate()}
      >
        <Icon name="rotate" />
      </button>
      <button
        class="icon"
        aria-label="Flip left and right"
        data-hint="Mirrors the picture, so that left becomes right."
        onclick={() => drawing.flip("across")}
      >
        <Icon name="across" />
      </button>
      <button
        class="icon"
        aria-label="Flip top and bottom"
        data-hint="Turns the picture upside down, as in water."
        onclick={() => drawing.flip("down")}
      >
        <Icon name="down" />
      </button>
    </div>
  {:else if tool === "adjust"}
    {@render tone("Brightness", "brightness")}
    {@render tone("Contrast", "contrast")}
    {@render tone("Saturation", "saturation")}
    <div class="buttons">
      <button
        data-hint="Goes back to the colors as they were."
        onclick={() => drawing.discard()}
      >
        Reset
      </button>
      <button
        class="primary"
        data-hint="Takes over the new colors."
        onclick={() => drawing.applyAdjustment()}
      >
        Apply
      </button>
    </div>
  {:else if tool === "move"}
    <p>
      Drag to move the picture. Two fingers, or the wheel with Ctrl, zoom in and
      out.
    </p>
  {/if}
</div>

<style>
  .options,
  form {
    display: grid;
    align-content: start;
    gap: 0.75rem;
  }

  .options {
    grid-template-columns: minmax(0, 1fr);
  }

  label {
    display: grid;
    gap: 0.25rem;
  }

  /* Not an output, which would take the label from the input. */
  b {
    font-weight: normal;
  }

  label > span {
    display: flex;
    justify-content: space-between;
  }

  .check {
    display: flex;
    align-items: center;
    gap: 0.5rem;
  }

  input[type="range"] {
    width: 100%;
    margin: 0;
    padding: 0;
    accent-color: var(--primary);
  }

  input[type="checkbox"] {
    accent-color: var(--primary);
  }

  textarea {
    width: 100%;
    padding: 0.4rem 0.5rem;
    border: 1px solid var(--axis);
    border-radius: 6px;
    background: var(--surface);
    color: var(--ink);
    /* Smaller text makes iPhones zoom in. */
    font: inherit;
    font-size: 16px;
    resize: vertical;
  }

  .color {
    display: flex;
    gap: 0.5rem;
  }

  .swatch {
    position: relative;
    flex: none;
    width: 2.75rem;
    overflow: hidden;
    border: 1px solid var(--axis);
    border-radius: 6px;
    background: repeating-conic-gradient(#c8c8c8 0 25%, #f4f4f4 0 50%) 0 0 /
      12px 12px;
  }

  .swatch:focus-within {
    outline: 2px solid var(--accent);
  }

  .swatch span,
  .swatch input {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
  }

  .swatch input {
    padding: 0;
    opacity: 0;
    cursor: pointer;
  }

  .code {
    flex: 1;
    min-width: 0;
    font-family: ui-monospace, monospace;
    font-size: 13px;
  }

  .sides {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 0.5rem;
  }

  .sides input {
    width: 100%;
    padding: 0.4rem 0.5rem;
  }

  .buttons,
  .turns {
    display: flex;
    gap: 0.5rem;
  }

  .buttons button {
    flex: 1;
    padding: 0.4rem 0.5rem;
  }

  p {
    margin: 0;
    color: var(--ink-2);
    font-size: 13px;
  }
</style>
