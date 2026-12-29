<script lang="ts">
  import type { SheetView } from "./workbook";

  let { views }: { views: SheetView[] } = $props();
  let chosen = $state(0);
  const view = $derived(views[chosen]);
</script>

<div class="book">
  {#if views.length > 1}
    <div class="tabs" role="group" aria-label="Sheets">
      {#each views as { name }, index (index)}
        <button
          aria-pressed={index === chosen}
          onclick={() => (chosen = index)}
        >
          {name}
        </button>
      {/each}
    </div>
  {/if}
  {#if view}
    {#each view.notes as note (note)}
      <p>{note}</p>
    {/each}
    <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
    <div class="sheet" role="region" aria-label={view.name} tabindex="0">
      {#key view}
        <table>
          <colgroup>
            <col style="width: 3rem" />
            {#each view.columns as { name, width } (name)}
              <col style="width: {width}px" />
            {/each}
          </colgroup>
          <thead>
            <tr>
              <th></th>
              {#each view.columns as { name } (name)}
                <th scope="col">{name}</th>
              {/each}
            </tr>
          </thead>
          <tbody>
            {#each view.rows as { number, cells } (number)}
              <tr>
                <th scope="row">{number}</th>
                {#each cells as cell, index (index)}
                  {#if cell}
                    <td
                      class={{ formula: cell.isFormula }}
                      style={cell.style}
                      rowspan={cell.rows}
                      colspan={cell.columns}
                      title={cell.text || undefined}
                    >
                      {cell.text}
                    </td>
                  {/if}
                {/each}
              </tr>
            {/each}
          </tbody>
        </table>
      {/key}
    </div>
  {/if}
</div>

<style>
  .book {
    display: flex;
    flex-direction: column;
    height: 100dvh;
  }

  .tabs {
    display: flex;
    flex: none;
    gap: 0.25rem;
    padding: 0.5rem;
    overflow-x: auto;
  }

  button {
    flex: none;
    padding: 0.35rem 0.75rem;
    border: 1px solid var(--axis);
    border-radius: 6px;
    background: var(--surface);
    color: var(--ink);
    font: inherit;
    font-size: 14px;
    cursor: pointer;
  }

  [aria-pressed="true"] {
    background: var(--track);
    font-weight: 600;
  }

  p {
    flex: none;
    margin: 0;
    padding: 0.25rem 0.75rem;
    color: var(--ink-2);
    font-size: 13px;
  }

  /* The colors of a workbook are made for white paper. */
  .sheet {
    flex: 1;
    min-height: 0;
    overflow: auto;
    background: #ffffff;
    color: #000000;
  }

  table {
    /* With `fixed`, only the given widths count. */
    width: 0;
    border-collapse: separate;
    border-spacing: 0;
    font-family: Calibri, Carlito, sans-serif;
    font-size: 15px;
    table-layout: fixed;
  }

  th,
  td {
    padding: 0.1rem 0.25rem;
    overflow: hidden;
    border: 0 solid #d9d9d9;
    border-width: 0 1px 1px 0;
    text-overflow: ellipsis;
    vertical-align: bottom;
    white-space: pre;
  }

  td {
    overflow-wrap: anywhere;
  }

  th {
    position: sticky;
    left: 0;
    background: #f0f0f0;
    color: #555555;
    font-size: 13px;
    font-weight: normal;
  }

  thead th {
    top: 0;
    z-index: 1;
  }

  thead th:first-child {
    z-index: 2;
  }

  .formula {
    color: #555555;
    font-family: ui-monospace, monospace;
    font-size: 13px;
  }
</style>
