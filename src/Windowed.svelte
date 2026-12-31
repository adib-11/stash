<script lang="ts" module>
  export type View = "grid" | "list" | "masonry";
</script>

<script lang="ts" generics="T extends { id: number }">
  import { onMount, tick, untrack, type Snippet } from "svelte";

  let { items, view, dense, text, children, more, total, pinned }: {
    items: T[];
    view: View;
    dense: boolean;
    /** Title, summary and whether a picture exists. Masonry reserves room for these. */
    text: (item: T) => [string, string, boolean];
    more: () => Promise<void>;
    total: number;
    pinned: number | null;
    children: Snippet<[T]>;
  } = $props();

  let container: HTMLDivElement;
  let width = $state(0), top = $state(0), height = $state(0);
  let focused = $state<number | null>(null);

  function measure() {
    width = container.clientWidth;
    top = container.getBoundingClientRect().top;
    height = window.innerHeight;
  }

  onMount(() => {
    measure();
    // Changing the column count also changes the observed height. Defer writes
    // until the next frame to keep the resize notification cycle read-only.
    let frame = 0;
    const observer = new ResizeObserver(() => {
      cancelAnimationFrame(frame);
      frame = requestAnimationFrame(measure);
    });
    observer.observe(document.body);
    observer.observe(container);
    return () => {
      cancelAnimationFrame(frame);
      observer.disconnect();
    };
  });

  // Each card goes to the shortest column, so tops never decrease and the visible range can be
  // searched. Cards of equal height fill ordinary rows.
  const layout = $derived.by(() => {
    const list = view === "list", masonry = view === "masonry";
    const gap = list ? (dense ? 6 : 10) : dense ? 12 : Math.min(28, Math.max(14, width * 0.016));
    const columns = list ? 1 : Math.max(1, Math.floor((width + gap) / ((dense ? 230 : 310) + gap)));
    const cell = Math.max(0, (width + gap) / columns - gap);
    const picture = Math.ceil((cell - 2) / 1.92);
    // Reserve room for two lines each of title and summary in grid view.
    const row = list ? (dense ? 62 : 106) : picture + (dense ? 138 : 224);
    const ends = new Float64Array(columns);
    const tops = new Float64Array(items.length), heights = new Float64Array(items.length);
    const column = new Uint16Array(items.length);
    const shapes = masonry ? items.map((item) => shape(...text(item), cell, picture)) : [];
    let tallest = row;
    for (let i = 0; i < items.length; i++) {
      let at = 0;
      for (let k = 1; k < columns; k++) if (ends[k] < ends[at]) at = k;
      column[i] = at;
      tops[i] = ends[at];
      heights[i] = shapes[i]?.height ?? row;
      ends[at] += heights[i] + gap;
      tallest = Math.max(tallest, heights[i]);
    }
    return { gap, cell, tops, heights, column, shapes, tallest, height: Math.max(0, Math.max(...ends) - gap) };
  });
  // Estimate lines from an average letter width, and pictures keep the preview shape because
  // their real size is unknown until they load. Store picture dimensions if exact heights matter.
  function shape(title: string, summary: string, pictured: boolean, cell: number, picture: number) {
    const room = Math.max(60, cell - (dense ? 30 : 42));
    const lines = (value: string, size: number, most: number) =>
      Math.min(most, Math.max(1, Math.ceil((value.length * size * 0.54) / room)));
    const strip = pictured ? picture : Math.ceil(picture * 0.6);
    const head = lines(title, dense ? 16 : 20, 3), rest = lines(summary, 14, dense ? 3 : 7);
    return {
      strip, head, rest,
      height: strip + head * (dense ? 20 : 24) + rest * 22 + (dense ? 96 : 130),
    };
  }
  /** The first card that starts at or below this position. */
  function find(tops: Float64Array, y: number) {
    let low = 0, high = tops.length;
    while (low < high) {
      const middle = (low + high) >> 1;
      if (tops[middle] < y) low = middle + 1;
      else high = middle;
    }
    return low;
  }
  const first = $derived(find(layout.tops, -top - 3 * layout.tallest));
  // Keep a keyboard entry point even when the toolbar and collections fill a zoomed window.
  const last = $derived(Math.max(items.length ? 1 : 0, find(layout.tops, height - top + 2 * layout.tallest)));
  const held = $derived(focused ?? pinned);
  const focusIndex = $derived(held === null ? -1 : items.findIndex((x) => x.id === held));
  let destination = $state(-1);
  const visible = $derived.by(() => {
    const start = first, end = last;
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
    if (source instanceof HTMLInputElement) return;
    if (!(source instanceof HTMLElement) || !container.contains(source) || focusIndex < 0) return;
    const aim = () => {
      const { column } = layout;
      let i = focusIndex;
      switch (event.key) {
        case "ArrowLeft": return i - 1;
        case "ArrowRight": return i + 1;
        case "Home": return 0;
        case "End": return items.length - 1;
        case "ArrowUp": do i--; while (i >= 0 && column[i] !== column[focusIndex]); return i;
        case "ArrowDown": do i++; while (i < items.length && column[i] !== column[focusIndex]); return i;
      }
    };
    let target = aim();
    if (target === undefined) return;
    event.preventDefault();
    if (target >= items.length && items.length < total) {
      await more();
      await tick();
      if (document.activeElement !== source) return;
      target = aim() ?? target;
    }
    const index = Math.max(0, Math.min(items.length - 1, target));
    if (index === focusIndex || !items[index]) return;
    await focusCard(index, source);
  }

  // Paging can finish before a scroll event, while only the old viewport is mounted.
  export async function focusCard(index: number, source?: HTMLElement) {
    if (!items[index]) return;
    destination = index;
    await tick();
    destination = -1;
    if (source && document.activeElement !== source) return;
    const button = container.querySelector<HTMLButtonElement>(`[aria-posinset="${index + 1}"] .card`);
    button?.focus({preventScroll:true});
    button?.scrollIntoView({block:"nearest"});
  }

  /** The first visible card and how far it is scrolled past, or nothing above the first card. */
  function locate(old: { items: T[]; layout: typeof layout }) {
    const offset = container ? -container.getBoundingClientRect().top : 0;
    if (offset <= 0) return;
    const { tops, heights, gap, tallest } = old.layout;
    let i = find(tops, offset - tallest - gap);
    while (i < tops.length && tops[i] + heights[i] + gap <= offset) i++;
    return i < tops.length ? { id: old.items[i].id, offset: offset - tops[i] } : undefined;
  }
  function reveal(anchor: { id: number; offset: number }) {
    const index = items.findIndex((x) => x.id === anchor.id);
    if (index < 0) return false;
    const position = layout.tops[index] + Math.min(anchor.offset, layout.heights[index]);
    const distance = position + container.getBoundingClientRect().top;
    if (Math.abs(distance) >= 1) {
      window.scrollBy(0, distance);
      measure();
    }
    return true;
  }
  export const place = () => locate({ items, layout });
  export { reveal };

  // Keep the first visible resource in place across reflow and background edits.
  let previous: { items: T[]; layout: typeof layout } | undefined;
  $effect.pre(() => {
    const next = { items, layout };
    const old = previous;
    previous = next;
    if (!old || !old.items.length || !next.items.length) return;
    const anchor = untrack(() => locate(old));
    if (anchor) tick().then(() => { if (container && next === previous) reveal(anchor); });
  });
</script>

<svelte:window onkeydown={navigate} onscroll={measure} onresize={measure} />
<div
  bind:this={container}
  class={["windowed", view, { dense }]}
  style:height={layout.height + "px"}
>
  {#each visible as i (items[i].id)}
    <article
      data-resource-id={items[i].id}
      aria-posinset={i + 1}
      aria-setsize={total}
      style:width={layout.cell + "px"}
      style:height={layout.heights[i] + "px"}
      style:top={layout.tops[i] + "px"}
      style:left={layout.column[i] * (layout.cell + layout.gap) + "px"}
      style:--strip={layout.shapes[i] && layout.shapes[i].strip + "px"}
      style:--head={layout.shapes[i]?.head}
      style:--rest={layout.shapes[i]?.rest}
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
