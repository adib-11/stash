<script lang="ts" generics="T extends { id: number }">
  import { onMount, tick, untrack, type Snippet } from "svelte";

  let { items, compact, children, more, total, pinned }: {
    items: T[];
    compact: boolean;
    more: () => Promise<void>;
    total: number;
    pinned: number | null;
    children: Snippet<[T]>;
  } = $props();

  let container: HTMLDivElement;
  let width = $state(0), top = $state(0), height = $state(0);
  let focused = $state<number | null>(null);

  function measure() {
    top = container.getBoundingClientRect().top;
    height = window.innerHeight;
  }

  onMount(() => {
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(document.body);
    return () => observer.disconnect();
  });

  const layout = $derived.by(() => {
    const gap = compact ? 10 : Math.min(28, Math.max(14, width * 0.016));
    const columns = compact ? 1 : Math.max(1, Math.floor((width + gap) / (310 + gap)));
    const cell = Math.max(0, (width + gap) / columns - gap);
    // Reserve room for two lines each of title and summary in grid view.
    const row = compact ? 106 : Math.ceil((cell - 2) / 1.92) + 224;
    return { gap, columns, cell, row, stride: row + gap };
  });
  const rows = $derived(Math.ceil(items.length / layout.columns));
  const first = $derived(Math.max(0, Math.floor(-top / layout.stride) - 2));
  const last = $derived(Math.min(rows, Math.ceil((height - top) / layout.stride) + 2));
  const focusIndex = $derived((pinned ?? focused) === null ? -1 : items.findIndex((x) => x.id === (pinned ?? focused)));
  let destination = $state(-1);
  const visible = $derived.by(() => {
    const start = first * layout.columns;
    const end = Math.min(items.length, last * layout.columns);
    const indexes: number[] = [];
    if (focusIndex >= 0 && focusIndex < start) indexes.push(focusIndex);
    for (let i = start; i < end; i++) indexes.push(i);
    if (focusIndex >= start && focusIndex >= end) indexes.push(focusIndex);
    if (destination >= 0 && destination < items.length && !indexes.includes(destination)) {
      indexes.push(destination);
      indexes.sort((a,b) => a-b);
    }
    return indexes;
  });

  async function navigate(event: KeyboardEvent) {
    if (event.altKey || event.ctrlKey || event.metaKey || event.shiftKey || event.defaultPrevented) return;
    const source = event.target;
    if (!(source instanceof HTMLElement) || !container.contains(source) || focusIndex < 0) return;
    const steps: Record<string, number> = {
      ArrowLeft: -1, ArrowRight: 1, ArrowUp: -layout.columns, ArrowDown: layout.columns,
      Home: -focusIndex, End: items.length - 1 - focusIndex,
    };
    if (!Object.hasOwn(steps, event.key)) return;
    event.preventDefault();
    const target = focusIndex + steps[event.key];
    if (target >= items.length && items.length < total) {
      await more();
      await tick();
      if (document.activeElement !== source) return;
    }
    const index = Math.max(0, Math.min(items.length - 1, target));
    if (index === focusIndex || !items[index]) return;
    destination = index;
    await tick();
    destination = -1;
    if (document.activeElement !== source) return;
    const button = container.querySelector<HTMLButtonElement>(`[aria-posinset="${index + 1}"] .card`);
    button?.focus({preventScroll:true});
    button?.scrollIntoView({block:"nearest"});
  }

  // Keep the first visible resource in place across reflow and background edits.
  let previous: { items: T[]; columns: number; stride: number } | undefined;
  $effect.pre(() => {
    const next = { items, columns: layout.columns, stride: layout.stride };
    const old = previous;
    previous = next;
    if (!old || !old.items.length || !next.items.length || !container) return;
    const offset = -container.getBoundingClientRect().top;
    if (offset <= 0) return;
    const row = Math.floor(offset / old.stride);
    const anchor = old.items[row * old.columns];
    if (!anchor) return;
    const index = untrack(() => next.items.findIndex((x) => x.id === anchor.id));
    if (index < 0) return;
    const position = Math.floor(index / next.columns) * next.stride + offset % old.stride;
    if (position !== offset) {
      tick().then(() => {
        if (container && next === previous) {
          window.scrollBy(0, position + container.getBoundingClientRect().top);
          measure();
        }
      });
    }
  });
</script>

<svelte:window onkeydown={navigate} onscroll={measure} onresize={measure} />
<div
  bind:this={container}
  bind:clientWidth={width}
  class={["windowed", { compact }]}
  style:height={Math.max(0, rows * layout.stride - layout.gap) + "px"}
>
  {#each visible as i (items[i].id)}
    <article
      data-resource-id={items[i].id}
      aria-posinset={i + 1}
      aria-setsize={total}
      style:width={layout.cell + "px"}
      style:height={layout.row + "px"}
      style:top={Math.floor(i / layout.columns) * layout.stride + "px"}
      style:left={(i % layout.columns) * (layout.cell + layout.gap) + "px"}
      onfocusin={() => (focused = items[i].id)}
      onfocusout={() => (focused = null)}
    >
      {@render children(items[i])}
    </article>
  {/each}
</div>

<style>
  .windowed {
    position: relative;
    overflow-anchor: none;
  }
  article {
    position: absolute;
  }
</style>
