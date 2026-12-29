<script lang="ts">
  import Icon from "./Icon.svelte";
  import { fileUrl, getFile } from "./api";
  import type { FileInfo } from "./events";
  import { MAX_SIZE, type Format, type Report, type Task } from "./previews";

  interface Props {
    file: FileInfo;
    format: Format;
    onclose: () => void;
  }

  let { file, format, onclose }: Props = $props();

  let progress = $state<"loading" | "shown" | "failed">("loading");
  let dialog = $state<HTMLDialogElement>();
  let frame = $state<HTMLIFrameElement>();
  const isTooLarge = $derived(file.size > MAX_SIZE);

  $effect(() => {
    dialog?.showModal();
    // A proxy can forbid frames, and then nothing would ever happen.
    const timer = setTimeout(() => {
      if (!isReady) {
        progress = "failed";
      }
    }, 20_000);
    return () => {
      clearTimeout(timer);
    };
  });

  let isReady = false;

  async function receive({ source, data }: MessageEvent<Report>) {
    // Only the frame. It has no origin of its own to look at.
    if (!frame || source !== frame.contentWindow) {
      return;
    }
    if (data.state === "ready" && !isReady) {
      isReady = true;
      await send(frame);
    } else if (data.state === "shown") {
      progress = "shown";
    } else if (data.state === "failed") {
      progress = "failed";
    } else if (data.state === "close") {
      dialog?.close();
    }
  }

  async function send(frame: HTMLIFrameElement): Promise<void> {
    try {
      const bytes = await (await getFile(file.id)).arrayBuffer();
      const task: Task = { format, bytes };
      frame.contentWindow?.postMessage(task, "*", [bytes]);
    } catch {
      progress = "failed";
    }
  }
</script>

<svelte:window onmessage={receive} />

<dialog bind:this={dialog} {onclose} aria-labelledby="preview-title">
  <header>
    <h2 id="preview-title">{file.name}</h2>
    <a
      class="button icon"
      href={fileUrl(file.id)}
      download={file.name}
      aria-label="Download"
      title="Download"
    >
      <Icon name="download" />
    </a>
    <button
      class="icon"
      aria-label="Close"
      title="Close"
      onclick={() => dialog?.close()}
    >
      <Icon name="close" />
    </button>
  </header>
  {#if isTooLarge}
    <p role="alert">The file is too large for a preview. Please download it.</p>
  {:else if progress === "failed"}
    <p role="alert">This file cannot be shown here. Please download it.</p>
  {:else}
    <p role="status">
      {#if progress === "loading"}
        Opening the file…
      {:else}
        The file can look different in Office.
      {/if}
    </p>
    <iframe
      bind:this={frame}
      src="/preview.html"
      sandbox="allow-scripts"
      title="Content of {file.name}"
    ></iframe>
  {/if}
</dialog>

<style>
  dialog {
    flex-direction: column;
    width: min(70rem, calc(100vw - 2rem));
    max-width: none;
    height: calc(100dvh - 2rem);
    max-height: none;
    padding: 0;
    overflow: hidden;
    border: 1px solid var(--border);
    border-radius: 10px;
    background: var(--surface);
    color: var(--ink);
  }

  dialog[open] {
    display: flex;
  }

  dialog::backdrop {
    background: rgb(0 0 0 / 40%);
  }

  header {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    padding: 0.5rem 0.5rem 0 1rem;
  }

  h2 {
    flex: 1;
    min-width: 0;
    margin: 0;
    overflow: hidden;
    font-size: 17px;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  p {
    margin: 0;
    padding: 0 1rem 0.5rem;
    color: var(--ink-2);
    font-size: 13px;
  }

  iframe {
    flex: 1;
    width: 100%;
    min-height: 0;
    border: 0;
    border-top: 1px solid var(--border);
  }

  @media (max-width: 48rem) {
    dialog {
      width: 100vw;
      height: 100dvh;
      border: 0;
      border-radius: 0;
    }
  }
</style>
