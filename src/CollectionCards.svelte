<script lang="ts">
  import { collectionTarget } from "./Collections.svelte";

  let { groups, open, overview = false }: {
    groups: [string, number][];
    open: (name: string) => void;
    overview?: boolean;
  } = $props();
</script>

<div class={["collections", {overview}]} role="group" aria-label="Collections">
  {#each (overview ? groups.slice(0, 3) : groups) as [name, count], i (name)}
    <button class="group" title={name} data-collection-target={collectionTarget(name, null)}
      onclick={() => open(name)}>
      <strong>{name}</strong>
      <span>{count.toLocaleString()} saved</span>
      <span class={["artwork", ["folder", "notebook", "print"][i % 3]]} aria-hidden="true"></span>
    </button>
  {:else}
    <p>Topics appear here as links are processed. You can also assign a collection when saving.</p>
  {/each}
</div>

<style>
  .collections {
    display: grid;
    gap: 14px;
    grid-template-columns: repeat(auto-fill, minmax(min(224px, 100%), 1fr));
  }
  .overview {
    grid-template-columns: none;
    grid-auto-flow: column;
    grid-auto-columns: minmax(172px, 1fr);
    overflow-x: auto;
    margin: -5px -5px 18px;
    padding: 5px;
    scroll-padding: 5px;
    scroll-snap-type: x proximity;
  }
  .group {
    position: relative;
    flex-direction: column;
    align-items: flex-start;
    justify-content: flex-start;
    text-align: left;
    gap: 3px;
    overflow: hidden;
    scroll-snap-align: start;
    padding: 18px 20px 72px;
    border-radius: 20px;
    color: var(--ink);
    font-size: 14px;
    background: var(--coral);
  }
  .group:nth-child(3n + 2) { background: var(--butter); }
  .group:nth-child(3n) { background: var(--plum); color: white; }
  strong {
    width: 100%;
    font-size: 20px;
    font-weight: 700;
    letter-spacing: -0.6px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .artwork {
    position: absolute;
    right: 6px;
    bottom: -34px;
    width: 102px;
    height: 88px;
    border-radius: 10px;
    box-shadow: inset 1px 2px 2px #fff9, 0 5px 15px #40101c37;
    transform: rotate(9deg);
    transition: translate var(--motion-fast);
  }
  .group:is(:hover, :focus-visible) .artwork { translate: 0 -4px; }
  .artwork::before, .artwork::after {
    content: "";
    position: absolute;
    border-radius: inherit;
    box-shadow: inset 1px 2px 2px #fffb, 0 2px 5px #6b172925;
  }
  .folder {
    background: linear-gradient(135deg, #ffd75e, #d87a00);
    box-shadow: inset 1px 1px 2px white, 0 5px 15px #40101c37;
  }
  .folder::before {
    inset: 6px -2px 0 -10px;
    background: linear-gradient(135deg, white, #ffe6be);
    transform: rotate(-5deg);
  }
  .folder::after {
    inset: 17px 4px 0 -15px;
    background: linear-gradient(130deg, #fff2a9, #ffce55 42%, #ff971a);
    transform: skewX(18deg);
  }
  .notebook {
    width: 84px;
    height: 112px;
    bottom: -56px;
    right: 24px;
    transform: rotate(-19deg);
    background: linear-gradient(110deg, #ff6341, #db2442);
    box-shadow: inset 2px 2px 2px #fff9, 2px 3px #fff8e1, 6px 6px #9b222d;
  }
  .notebook::before {
    inset: 10px 14px auto 14px;
    height: 22px;
    border-radius: 3px;
    background: repeating-linear-gradient(#fff9e9 0 6px, #dcc2af 6px 7px);
  }
  .notebook::after {
    inset: 0 8px 0 auto;
    width: 4px;
    background: #6c1837;
  }
  .print {
    transform: rotate(15deg);
    right: 14px;
    background: linear-gradient(150deg, white, #dacbea);
    box-shadow: -8px 6px 0 #ca9eeb, -12px 12px 0 #805793;
  }
  .print::before {
    inset: 7px 7px 14px;
    border-radius: 4px;
    background: radial-gradient(circle at 70% 24%, #ffe591 0 10%, transparent 11%),
      radial-gradient(ellipse at 95% 110%, #6061ce 0 47%, transparent 48%),
      radial-gradient(ellipse at 18% 120%, #9787fa 0 56%, transparent 57%),
      linear-gradient(#ffc5b6, #ec8499);
  }
</style>
