<script lang="ts">
  import { flushSync, untrack } from "svelte";

  import Spinner from "../Spinner.svelte";
  import type { Change, Result } from "./change.svelte";
  import { hasTip, isMarking, isShape, type Drawing } from "./drawing.svelte";
  import {
    fit,
    pinch,
    toPicture,
    zoom,
    type Point,
    type Rect,
    type Size,
    type View,
  } from "./geometry";
  import LabelInput from "./LabelInput.svelte";
  import { boxOf, caretOf, type Label } from "./labels";
  import { PenButton } from "./pen";

  let { drawing, change }: { drawing: Drawing; change: Change } = $props();

  let screen = $state.raw<Size>({ width: 0, height: 0 });
  let view = $state.raw<View>({ x: 0, y: 0, scale: 1 });
  /** Whether the whole picture is shown, also after the window changes. */
  let isFitted = $state(true);
  let hovered = $state.raw<Point | null>(null);
  let isSpaceDown = $state(false);
  let isPanning = $state(false);
  let isCtrlDown = $state(false);
  let isPenButtonDown = $state(false);
  const penButton = new PenButton();
  /** What began last, because not every browser tells it for a menu. */
  let isPen = false;

  const pointers = new Map<number, Point>();
  const { options } = $derived(drawing);
  const canPan = $derived(
    options.tool === "move" || isSpaceDown || change.working,
  );
  const takesAway = $derived(
    isMarking(options.tool) &&
      (options.removes || isCtrlDown || isPenButtonDown),
  );
  /** How far from the corner of a crop a finger or a mouse still catches it. */
  const REACH = 14;
  /** Phones zoom the whole page if the letters of a field are smaller. */
  const MIN_LETTERS = 16;
  const isTouched = matchMedia("(pointer: coarse)");
  let caret = $state(0);

  export function zoomBy(factor: number): void {
    isFitted = false;
    const middle = { x: screen.width / 2, y: screen.height / 2 };
    view = zoom(view, factor, middle);
  }

  export function showAll(): void {
    isFitted = true;
  }

  export function percent(): number {
    return Math.round(view.scale * 100);
  }

  const isWriting = $derived(drawing.typing !== null);

  $effect(() => {
    // Typing can move the picture, so it goes back afterwards.
    void isWriting;
    if (isFitted && screen.width > 0) {
      view = fit(drawing.size, screen);
    }
  });

  // The keyboard of a phone leaves little room, and a text can grow out of the window.
  $effect(() => {
    const { typing } = drawing;
    void [screen, caret];
    if (typing && screen.width > 0) {
      view = reveal(
        untrack(() => view),
        typing,
      );
    }
  });

  /** Moves the picture so that the label can be seen, or at least where the cursor is. */
  function reveal(view: View, label: Label): View {
    const letters = label.size * view.scale;
    const { scale, x, y } =
      isTouched.matches && letters < MIN_LETTERS
        ? zoom(view, MIN_LETTERS / letters, {
            x: view.x + label.x * view.scale,
            y: view.y + label.y * view.scale,
          })
        : view;
    const [box, cursor] = [boxOf(label), caretOf(label, caret)];
    /** How far it has to move along one side of the window. */
    const shift = (from: number, length: number, side: number): number => {
      const margin = Math.max(0, Math.min(REACH, (side - length) / 2));
      return (
        Math.max(0, margin - from) -
        Math.max(0, from + length - (side - margin))
      );
    };
    const along = (
      at: number,
      all: [number, number],
      part: [number, number],
      side: number,
    ): number => {
      const [from, length] = all[1] * scale <= side ? all : part;
      return at + shift(at + from * scale, length * scale, side);
    };
    return {
      scale,
      x: along(x, [box.x, box.width], [cursor.x, 0], screen.width),
      y: along(
        y,
        [box.y, box.height],
        [cursor.y, cursor.height],
        screen.height,
      ),
    };
  }

  // Another picture begins as a whole.
  $effect(() => {
    void drawing;
    isFitted = true;
  });

  function measure(node: HTMLElement): () => void {
    const observer = new ResizeObserver(() => {
      screen = { width: node.clientWidth, height: node.clientHeight };
    });
    observer.observe(node);
    // Not passive, because the page must not scroll or zoom itself.
    node.addEventListener("wheel", turn, { passive: false });
    return () => {
      observer.disconnect();
      node.removeEventListener("wheel", turn);
    };
  }

  const mount =
    (element: HTMLCanvasElement) =>
    (node: HTMLElement): void =>
      node.replaceChildren(element);

  function at(event: MouseEvent, node: Element): Point {
    const box = node.getBoundingClientRect();
    return { x: event.clientX - box.x, y: event.clientY - box.y };
  }

  function turn(event: WheelEvent): void {
    event.preventDefault();
    isFitted = false;
    // Some browsers count lines.
    const unit = event.deltaMode === WheelEvent.DOM_DELTA_LINE ? 20 : 1;
    if (event.ctrlKey || event.metaKey) {
      const point = at(event, event.currentTarget as Element);
      view = zoom(view, Math.exp(-event.deltaY * unit * 0.004), point);
    } else {
      const [dx, dy] = event.shiftKey
        ? [event.deltaY, event.deltaX]
        : [event.deltaX, event.deltaY];
      view = { ...view, x: view.x - dx * unit, y: view.y - dy * unit };
    }
  }

  type Pointer = PointerEvent & { currentTarget: HTMLElement };

  function down(event: Pointer): void {
    isPen = event.pointerType === "pen";
    isPenButtonDown = penButton.down(event);
    // Not the right button, but that of a pen is for the mark.
    if (event.button > 1 && !(isPen && isMarking(options.tool))) {
      return;
    }
    event.preventDefault();
    // A click beside a label ends typing, which the drawing has to know before the field does.
    const point = at(event, event.currentTarget);
    pointers.set(event.pointerId, point);
    if (pointers.size > 1) {
      // The first finger was not meant to draw.
      drawing.cancel();
      isPanning = true;
    } else if (event.button === 1 || canPan) {
      isPanning = true;
    } else if (change.result) {
      compare(point);
    } else {
      isCtrlDown = hasCtrl(event);
      drawing.down(toPicture(view, point), REACH / view.scale, takesAway);
    }
    // Otherwise a text field keeps the keys.
    if (document.activeElement instanceof HTMLElement) {
      document.activeElement.blur();
    }
    event.currentTarget.setPointerCapture(event.pointerId);
  }

  /** Moves the line between before and after. */
  function compare(point: Point): void {
    const share = toPicture(view, point).x / drawing.size.width;
    change.split = Math.min(1, Math.max(0, share));
  }

  function move(event: Pointer): void {
    if (penButton.move(event) && isMarking(options.tool)) {
      options.removes = !options.removes;
    }
    const node = event.currentTarget;
    const point = at(event, node);
    hovered = event.pointerType === "touch" ? null : point;
    const before = pointers.get(event.pointerId);
    if (!before) {
      return;
    }
    if (!isPanning && change.result) {
      compare(point);
      return;
    }
    if (!isPanning) {
      // The browser reports only some of the points at once.
      const all = event.getCoalescedEvents();
      const points = (all.length > 0 ? all : [event]).map((part) =>
        toPicture(view, at(part, node)),
      );
      drawing.move(points, event.shiftKey);
      return;
    }
    isFitted = false;
    const other = [...pointers].find(([id]) => id !== event.pointerId)?.[1];
    view = other
      ? pinch(view, [before, other], [point, other])
      : {
          ...view,
          x: view.x + point.x - before.x,
          y: view.y + point.y - before.y,
        };
    pointers.set(event.pointerId, point);
  }

  function up(event: Pointer): void {
    penButton.up(event);
    isPenButtonDown = false;
    if (!pointers.delete(event.pointerId)) {
      return;
    }
    if (!isPanning) {
      if (event.type === "pointerup") {
        drawing.up();
        // Phones show their keyboard only if the field gets the focus right now.
        flushSync();
      } else {
        drawing.cancel();
      }
    } else if (pointers.size === 0) {
      isPanning = false;
    }
  }

  const isTyping = (event: KeyboardEvent): boolean =>
    event.target instanceof Element &&
    event.target.matches("input, textarea, select, button, a");

  /** On a Mac, the other key is the usual one. */
  const hasCtrl = (event: MouseEvent | KeyboardEvent): boolean =>
    event.ctrlKey || event.metaKey;

  /** A Mac opens a menu with Ctrl, and a pen with its button. */
  function openMenu(event: MouseEvent): void {
    if (isMarking(options.tool) && (isPen || hasCtrl(event))) {
      event.preventDefault();
    }
  }

  function press(event: KeyboardEvent): void {
    isCtrlDown = hasCtrl(event);
    if (event.key === " " && !isTyping(event)) {
      event.preventDefault();
      isSpaceDown = true;
    }
  }

  /** What of a text is below the mouse. */
  const caught = $derived(
    hovered && options.tool === "text"
      ? drawing.labelAt(toPicture(view, hovered), REACH / view.scale)
      : null,
  );
  const cursor = $derived(
    isPanning
      ? "grabbing"
      : canPan
        ? "grab"
        : change.result
          ? "ew-resize"
          : hasTip(options.tool)
            ? "none"
            : caught === "corner"
              ? "nwse-resize"
              : caught === "label"
                ? "move"
                : options.tool === "text"
                  ? "text"
                  : isShape(options.tool) ||
                      ["picker", "crop"].includes(options.tool)
                    ? "crosshair"
                    : "default",
  );
</script>

<svelte:window
  onkeydown={press}
  onkeyup={(event) => {
    isCtrlDown = hasCtrl(event);
    if (event.key === " ") {
      isSpaceDown = false;
    }
  }}
  onblur={() => {
    isSpaceDown = false;
    isCtrlDown = false;
  }}
/>

{#snippet after({ canvas, rect, replaces }: Result)}
  <div
    class={{ after: true, whole: replaces }}
    style:clip-path="inset(0 0 0 {change.split * 100}%)"
  >
    <div
      class="picture"
      style:left="{(rect.x / drawing.size.width) * 100}%"
      style:top="{(rect.y / drawing.size.height) * 100}%"
      style:width="{(rect.width / drawing.size.width) * 100}%"
      style:height="{(rect.height / drawing.size.height) * 100}%"
      {@attach mount(canvas)}
    ></div>
  </div>
  <div class="split" style:left="{change.split * 100}%"></div>
{/snippet}

{#snippet frame({ x, y, width, height }: Rect, kind: "crop" | "text")}
  <div
    class={kind}
    style:left="{x * view.scale}px"
    style:top="{y * view.scale}px"
    style:width="{width * view.scale}px"
    style:height="{height * view.scale}px"
  >
    {#if kind === "crop"}<i></i><i></i><i></i>{/if}<i></i>
  </div>
{/snippet}

<div
  class="screen"
  role="application"
  aria-label="Picture"
  style:cursor
  {@attach measure}
  onpointerdown={down}
  onpointermove={move}
  onpointerup={up}
  onpointercancel={up}
  onpointerleave={() => (hovered = null)}
  oncontextmenu={openMenu}
>
  <div
    class={{ sheet: true, pixels: view.scale >= 3 }}
    style:width="{drawing.size.width * view.scale}px"
    style:height="{drawing.size.height * view.scale}px"
    style:transform="translate({view.x}px, {view.y}px)"
  >
    <div
      class="picture"
      style:filter={drawing.filter}
      {@attach mount(drawing.board.element)}
    ></div>
    {#if isMarking(options.tool) && drawing.mark && !change.result}
      <div
        class={{ picture: true, mark: true, working: change.working }}
        {@attach mount(drawing.mark.element)}
      ></div>
    {/if}
    {#if change.result}
      {@render after(change.result)}
    {/if}
    {#if drawing.crop}
      {@render frame(drawing.crop, "crop")}
    {/if}
    {#if drawing.typing}
      {#key drawing.typing.id}
        <LabelInput
          {drawing}
          label={drawing.typing}
          scale={view.scale}
          bind:caret
        />
      {/key}
    {:else if drawing.selected}
      {@render frame(boxOf(drawing.selected), "text")}
    {/if}
  </div>
  {#if hovered && hasTip(options.tool) && !canPan && !change.result}
    <div
      class={{ tip: true, away: takesAway }}
      style:width="{options.tip * view.scale}px"
      style:height="{options.tip * view.scale}px"
      style:transform="translate({hovered.x}px, {hovered.y}px) translate(-50%,
      -50%)"
    ></div>
  {/if}
  {#if change.working}
    <div class="wait"><Spinner /></div>
  {/if}
</div>

<style>
  .screen {
    position: relative;
    min-width: 0;
    min-height: 0;
    overflow: hidden;
    background: var(--plane);
    /* The fingers draw. */
    touch-action: none;
    user-select: none;
    -webkit-user-select: none;
  }

  .sheet {
    position: absolute;
    top: 0;
    left: 0;
    /* Shows where the picture is transparent. */
    background: repeating-conic-gradient(#c8c8c8 0 25%, #f4f4f4 0 50%) 0 0 /
      16px 16px;
    box-shadow: 0 0 0 1px var(--axis);
  }

  .picture,
  .picture :global(canvas) {
    display: block;
    width: 100%;
    height: 100%;
  }

  .pixels :global(canvas) {
    image-rendering: pixelated;
  }

  .mark,
  .after,
  .after .picture {
    position: absolute;
  }

  .mark,
  .after {
    inset: 0;
    pointer-events: none;
  }

  .whole {
    background: inherit;
  }

  .working {
    animation: pulse 1.6s ease-in-out infinite alternate;
  }

  @keyframes pulse {
    to {
      opacity: 0.35;
    }
  }

  /* On a plate, so that it is visible on any picture. */
  .wait {
    position: absolute;
    top: 50%;
    left: 50%;
    padding: 0.35em;
    border-radius: 50%;
    background: var(--surface);
    box-shadow: 0 1px 6px rgb(0 0 0 / 40%);
    font-size: 32px;
    transform: translate(-50%, -50%);
    pointer-events: none;
  }

  .wait :global(.wheel) {
    display: block;
    margin: 0;
  }

  .split {
    position: absolute;
    top: 0;
    bottom: 0;
    width: 2px;
    margin-left: -1px;
    background: #fff;
    box-shadow: 0 0 0 1px rgb(0 0 0 / 50%);
    pointer-events: none;
  }

  .crop,
  .text,
  .tip {
    position: absolute;
    pointer-events: none;
  }

  .crop {
    outline: 1px solid #fff;
    /* Darkens what will be cut off, but nothing outside of the canvas. */
    box-shadow: 0 0 0 200vmax rgb(0 0 0 / 50%);
  }

  .sheet:has(.crop) {
    overflow: clip;
  }

  .crop i {
    position: absolute;
    width: 14px;
    height: 14px;
    border: 3px solid #fff;
    filter: drop-shadow(0 0 1px #000);
  }

  .crop i:nth-child(1) {
    top: 0;
    left: 0;
    border-right: 0;
    border-bottom: 0;
  }

  .crop i:nth-child(2) {
    top: 0;
    right: 0;
    border-bottom: 0;
    border-left: 0;
  }

  .crop i:nth-child(3) {
    bottom: 0;
    left: 0;
    border-top: 0;
    border-right: 0;
  }

  .crop i:nth-child(4) {
    right: 0;
    bottom: 0;
    border-top: 0;
    border-left: 0;
  }

  .text {
    border: 1px dashed #fff;
    outline: 1px dashed #000;
  }

  /* The corner that changes the size. */
  .text i {
    position: absolute;
    right: -6px;
    bottom: -6px;
    width: 12px;
    height: 12px;
    border: 2px solid #fff;
    border-radius: 50%;
    background: var(--accent);
    box-shadow: 0 0 0 1px rgb(0 0 0 / 60%);
  }

  .tip {
    top: 0;
    left: 0;
    min-width: 3px;
    min-height: 3px;
    border: 1px solid #fff;
    border-radius: 50%;
    /* Visible on any color. */
    mix-blend-mode: difference;
  }

  /* Takes away from the mark. */
  .away {
    display: grid;
    place-items: center;
    border-style: dashed;
    color: #fff;
  }

  .away::after {
    content: "−";
    line-height: 0;
  }
</style>
