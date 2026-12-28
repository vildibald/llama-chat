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
    picture: "M4 5h16v14H4zM4 16l5-5 4 4 2-2 5 5M15 9.5v.01",
    info: "M12 3a9 9 0 1 0 0 18a9 9 0 1 0 0-18zM12 11v5M12 8v.01",
    warning: "M12 4L2.5 20h19zM12 10v4M12 17v.01",
    announce: "M4 10v4h3l9 5V5l-9 5zM19.5 9.5a4 4 0 0 1 0 5",
    close: "M6 6l12 12M18 6L6 18",
  };

  export type IconName = keyof typeof paths;
</script>

<script lang="ts">
  let { name }: { name: IconName } = $props();
</script>

<svg viewBox="0 0 24 24" aria-hidden="true"><path d={paths[name]} /></svg>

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
</style>
