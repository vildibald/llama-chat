<script module lang="ts">
  /** Lines on a grid of 24. */
  const paths = {
    menu: "M4 7h16M4 12h16M4 17h16",
    plus: "M12 5v14M5 12h14",
    edit: "M4 20h4L19 9l-4-4L4 16zM13 7l4 4",
    delete: "M5 7h14M10 7V4h4v3M7 7l1 13h8l1-13M10 11v5M14 11v5",
    send: "M12 19V5M6 11l6-6 6 6",
    stop: "M7 7h10v10H7z",
    logout: "M10 5H5v14h5M14 8l4 4-4 4M9 12h9",
    tools:
      "M14.5 6.5a4 4 0 0 1 5-2l-2.7 2.7 2 2 2.7-2.7a4 4 0 0 1-5.4 5L8 19.6a2 2 0 0 1-3-3l8.1-8.1a4 4 0 0 1 1.4-2z",
    skills:
      "M12 6.5C10 5 7 4.5 4 5v13c3-.5 6 0 8 1.5c2-1.5 5-2 8-1.5V5c-3-.5-6 0-8 1.5zM12 6.5v13",
    download: "M12 4v11M7 10l5 5 5-5M5 20h14",
    attach:
      "M19.5 11.5l-7.8 7.8a4.6 4.6 0 0 1-6.5-6.5l8.3-8.3a3.1 3.1 0 0 1 4.4 4.4l-8.3 8.3a1.5 1.5 0 0 1-2.2-2.2l7.3-7.3",
    file: "M6 3h8l4 4v14H6zM14 3v4h4M9 12h6M9 16h6",
    picture: "M4 5h16v14H4zM4 16l5-5 4 4 2-2 5 5M15 9.5v.01",
    info: "M12 3a9 9 0 1 0 0 18a9 9 0 1 0 0-18zM12 11v5M12 8v.01",
    warning: "M12 4L2.5 20h19zM12 10v4M12 17v.01",
    // A notebook.
    memory: "M6 3h13v18H6zM3.5 7.5H8M3.5 12H8M3.5 16.5H8M11.5 8H16M11.5 12H16",
    announce: "M4 10v4h3l9 5V5l-9 5zM19.5 9.5a4 4 0 0 1 0 5",
    // Sliders.
    models:
      "M4 8h8M17 8h3M4 16h3M12 16h8M12 8a2.5 2.5 0 1 0 5 0a2.5 2.5 0 1 0-5 0zM7 16a2.5 2.5 0 1 0 5 0a2.5 2.5 0 1 0-5 0z",
    expand: "M7 10l5 5 5-5",
    close: "M6 6l12 12M18 6L6 18",
    // Of the editor.
    editor: "M4 5h16v9M4 5v14h8M4 15l5-5 3 3M15 20l5-5 2 2-5 5h-2z",
    chats: "M4 5h16v11H11l-4 4v-4H4z",
    undo: "M9 6L4 11l5 5M4 11h10a5 5 0 0 1 0 9h-3",
    redo: "M15 6l5 5-5 5M20 11H10a5 5 0 0 0 0 9h3",
    fit: "M4 9V4h5M15 4h5v5M20 15v5h-5M9 20H4v-5",
    save: "M5 4h11l3 3v13H5zM8 4v5h7V4M8 20v-7h8v7",
    versions: "M12 4a8 8 0 1 1-7.5 5.2M4 4v5h5M12 8v4l3 2",
    move: "M12 3v18M3 12h18M9.5 5.5L12 3l2.5 2.5M9.5 18.5L12 21l2.5-2.5M5.5 9.5L3 12l2.5 2.5M18.5 9.5L21 12l-2.5 2.5",
    magic: "M4 20L13 11",
    magicEraser: "M8 21l-5-5L11 8l5 5-8 8zM7 12l5 5M8 21h12",
    brush:
      "M20 4L10.5 13.5M4 20c4 0 6.5-1 6.5-4a2.5 2.5 0 0 0-5 0c0 2-1.5 4-1.5 4z",
    eraser: "M9 19l-5-5L14 4l6 6-9 9zM9 9l6 6M9 19h11",
    blur: "M12 3.5c4 5 6 7.5 6 10.5a6 6 0 0 1-12 0c0-3 2-5.5 6-10.5zM9.5 14a2.5 2.5 0 0 0 2.5 2.5",
    picker:
      "M14 6l4 4M12.5 7.5l4 4M20 4a2 2 0 0 0-3 0l-3 3 3 3 3-3a2 2 0 0 0 0-3zM13.5 9L5 17.5V20h2.5L16 11.5",
    line: "M5 19L19 5",
    arrow: "M5 19L19 5M10 5h9v9",
    rectangle: "M4 6h16v12H4z",
    ellipse: "M12 6c5 0 8.5 2.7 8.5 6s-3.5 6-8.5 6-8.5-2.7-8.5-6S7 6 12 6z",
    text: "M5 7V5h14v2M12 5v14M9 19h6",
    crop: "M7 3v14h14M3 7h14v14",
    resize: "M4 4h16v16H4zM9 15l6-6M11 9h4v4M9 11v4h4",
    adjust: "M12 4a8 8 0 1 0 0 16zM12 4a8 8 0 0 1 0 16",
    rotate: "M19 12a7 7 0 1 1-2.5-5.4M17 3v4h-4",
    across: "M12 3v18M9 7L4 17h5zM15 7l5 10h-5z",
    down: "M3 12h18M7 9L17 4v5zM7 15l10 5v-5z",
  };

  /** Around the wand of `magic`, which has colors so that it stands out. */
  const FEW_STARS =
    "M18 1.5Q18 6 22.5 6Q18 6 18 10.5Q18 6 13.5 6Q18 6 18 1.5zM20 12.5Q20 15 22.5 15Q20 15 20 17.5Q20 15 17.5 15Q20 15 20 12.5z";
  const STARS =
    "M17 2.0Q17 6.5 21.5 6.5Q17 6.5 17 11.0Q17 6.5 12.5 6.5Q17 6.5 17 2.0zM7.5 3Q7.5 6 10.5 6Q7.5 6 7.5 9Q7.5 6 4.5 6Q7.5 6 7.5 3zM19 13Q19 16 22 16Q19 16 19 19Q19 16 16 16Q19 16 19 13z";

  export type IconName = keyof typeof paths;
</script>

<script lang="ts">
  let { name }: { name: IconName } = $props();
</script>

<svg viewBox="0 0 24 24" aria-hidden="true">
  <path class={{ wand: name === "magic" }} d={paths[name]} />
  {#if name === "magic"}<path class="stars" d={STARS} />{/if}
  {#if name === "magicEraser"}<path class="stars" d={FEW_STARS} />{/if}
</svg>

<style>
  svg {
    display: block;
    width: 1.25rem;
    height: 1.25rem;
    fill: none;
    stroke: currentColor;
    stroke-width: 1.75;
    stroke-linecap: round;
    stroke-linejoin: round;
  }

  .wand {
    stroke: var(--primary);
    stroke-width: 3;
  }

  .stars {
    fill: var(--stars);
    stroke: var(--stars);
    stroke-width: 0.75;
  }
</style>
