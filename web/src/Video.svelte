<script lang="ts">
  import {
    cancelVideo,
    explain,
    explainCode,
    fileUrl,
    getVideo,
    isCode,
    type Video,
  } from "./api";

  let { id }: { id: string } = $props();
  let video = $state.raw<Video | null>(null);
  /** Why the state is not known. */
  let problem = $state("");
  let cancelling = $state(false);

  const POLL = 2000;
  const isRunning = $derived(
    video?.status === "queued" || video?.status === "running",
  );

  // It goes on without this page, which only asks how far it is.
  $effect(() => {
    const wanted = id;
    let timer: ReturnType<typeof setTimeout> | undefined;
    let isGone = false;
    const look = async (): Promise<void> => {
      let isFinal = false;
      try {
        const found = await getVideo(wanted);
        if (isGone) {
          return;
        }
        video = found;
        problem = "";
        isFinal = found.status === "done" || found.status === "failed";
      } catch (error) {
        problem = explain(error);
        isFinal = isCode(error, "not-found") || isCode(error, "not-logged-in");
      }
      if (!isFinal && !isGone) {
        timer = setTimeout(() => void look(), POLL);
      }
    };
    void look();
    return () => {
      isGone = true;
      clearTimeout(timer);
    };
  });

  async function cancel(): Promise<void> {
    cancelling = true;
    try {
      await cancelVideo(id);
      video = await getVideo(id);
    } catch (error) {
      problem = explain(error);
    } finally {
      cancelling = false;
    }
  }
</script>

{#if video?.status === "done" && video.file}
  {#if video.file.mime.startsWith("video/")}
    <!-- svelte-ignore a11y_media_has_caption: nobody knows what is in it -->
    <video
      src={fileUrl(video.file.id)}
      controls
      preload="metadata"
      aria-label="Video"
    ></video>
  {/if}
  <a class="download" href={fileUrl(video.file.id)} download={video.file.name}>
    Download video
  </a>
{:else if video?.status === "failed"}
  <p class="state">
    {explainCode(video.error ?? "")}
    {#if video.message}<span class="detail">{video.message}</span>{/if}
  </p>
{:else if isRunning && video}
  <div class="state" role="group" aria-label="Video in progress">
    <span role="status">
      {#if problem}
        {problem}
      {:else if video.status === "queued"}
        The video waits for its turn…
      {:else}
        The video is being made…
        {#if video.progress !== null}{video.progress} %{/if}
      {/if}
    </span>
    <progress
      max="100"
      value={video.status === "running" ? video.progress : null}
      aria-label="Progress"
    ></progress>
    <button disabled={cancelling} onclick={cancel}>Cancel video</button>
  </div>
{:else}
  <p class="state">{problem || "Loading the video…"}</p>
{/if}

<style>
  video {
    display: block;
    max-width: 100%;
    max-height: 30rem;
    border-radius: 6px;
  }

  .download {
    width: fit-content;
    font-size: 13px;
  }

  .state {
    display: grid;
    justify-items: start;
    gap: 0.5rem;
    margin: 0;
    padding: 0.75rem;
    border: 1px solid var(--border);
    border-radius: 6px;
    background: var(--surface);
    overflow-wrap: anywhere;
  }

  .detail {
    color: var(--ink-2);
    font-size: 13px;
  }

  progress {
    width: 100%;
    accent-color: var(--primary);
  }

  button {
    padding: 0.25rem 0.6rem;
    font-size: 13px;
  }
</style>
