<script lang="ts">
  import { SlidersHorizontal } from "@lucide/svelte";
  import type { View } from "./Windowed.svelte";

  let { view = $bindable(), dense = $bindable(), inspector = $bindable(), hover = $bindable(), wide }: {
    view: View; dense: boolean; inspector: boolean; hover: boolean; wide: boolean;
  } = $props();
  let details: HTMLDetailsElement;
  const layouts: [View, string][] = [["grid", "Grid"], ["list", "List"], ["masonry", "Masonry"]];
  function keys(event: KeyboardEvent) {
    if (event.key !== "Escape" || !details.open) return;
    event.preventDefault();
    event.stopPropagation();
    details.open = false;
    details.querySelector("summary")?.focus();
  }
</script>

<svelte:document onpointerdown={(event) => {
  if (!details.contains(event.target as Node)) details.open = false;
}} />
<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<details bind:this={details} onkeydown={keys} onfocusout={(event) => {
  if (event.relatedTarget && !details.contains(event.relatedTarget as Node)) details.open = false;
}}>
  <summary class="round" title="View options" aria-label="View options"><SlidersHorizontal /></summary>
  <div>
    <fieldset>
      <legend>Layout</legend>
      {#each layouts as [value, label]}
        <label><input type="radio" name="layout" {value} bind:group={view} />{label}</label>
      {/each}
    </fieldset>
    <fieldset>
      <legend>Density</legend>
      <label><input type="radio" name="density" value={false} bind:group={dense} />Comfortable</label>
      <label><input type="radio" name="density" value={true} bind:group={dense} />Compact</label>
    </fieldset>
    <fieldset>
      <legend>Preview</legend>
      {#if wide}<label><input type="checkbox" bind:checked={inspector} />Side inspector</label>{/if}
      <label><input type="checkbox" bind:checked={hover} />Preview on hover</label>
    </fieldset>
  </div>
</details>

<style>
  details {
    position: relative;
  }
  summary {
    display: grid;
    place-items: center;
    list-style: none;
    cursor: pointer;
  }
  summary::-webkit-details-marker {
    display: none;
  }
  summary:focus-visible,
  input:focus-visible {
    outline: 2px solid var(--focus);
    outline-offset: 2px;
  }
  details > div {
    position: absolute;
    z-index: 4;
    right: 0;
    top: 54px;
    width: 210px;
    padding: 6px 18px 14px;
    border-radius: 20px;
    background: var(--bg);
    border: 1px solid var(--edge);
    box-shadow: 0 14px 40px #0004;
  }
  fieldset {
    border: 0;
    margin: 10px 0 0;
    padding: 0;
  }
  legend {
    color: var(--muted);
    font-size: 13px;
    padding: 0;
  }
  label {
    display: flex;
    align-items: center;
    gap: 9px;
    margin: 0;
    padding: 5px 0;
  }
  input {
    width: 16px;
    height: 16px;
    margin: 0;
    padding: 0;
    accent-color: var(--focus);
  }
</style>
