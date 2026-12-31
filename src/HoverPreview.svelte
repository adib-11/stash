<script lang="ts" generics="T extends { id: number; url: string; title: string; summary: string; description: string; notes: string }">
  import { onDestroy } from "svelte";
  import Picture from "./Picture.svelte";

  // Shows only what the library already has. The keyboard equivalent is Space on a card.
  let item = $state.raw<T | null>(null);
  let left = $state(0), top = $state(0);
  let timer: ReturnType<typeof setTimeout>;
  const width = 380, height = 440;

  export function enter(event: PointerEvent, next: T) {
    if (event.pointerType !== "mouse" || event.buttons) return;
    clearTimeout(timer);
    if (item?.id === next.id) return;
    const card = event.currentTarget as HTMLElement;
    timer = setTimeout(() => {
      if (!card.isConnected) return;
      const box = card.getBoundingClientRect();
      left = box.right + width + 8 <= innerWidth ? box.right - 8 : Math.max(8, box.left - width + 8);
      top = Math.max(8, Math.min(box.top, innerHeight - height - 8));
      item = next;
    }, 550);
  }
  // The delay lets the pointer cross from the card to the preview.
  export function leave() {
    clearTimeout(timer);
    timer = setTimeout(hide, 200);
  }
  export function hide() {
    clearTimeout(timer);
    item = null;
  }
  onDestroy(() => clearTimeout(timer));
</script>

<svelte:window onscroll={hide} onpointerdowncapture={hide} onkeydowncapture={hide} onblur={hide} />
{#if item}
  <div class="hover" aria-hidden="true" style:left={left + "px"} style:top={top + "px"} style:width={width + "px"}
    style:max-height={height + "px"} onpointerenter={() => clearTimeout(timer)} onpointerleave={leave}>
    <Picture {item} />
    <strong>{item.title || item.url}</strong>
    <p>{item.summary || item.description || item.notes}</p>
    <small>{item.url}</small>
  </div>
{/if}

<style>
  .hover {
    position: fixed;
    z-index: 5;
    overflow: hidden;
    padding: 14px;
    border-radius: 22px;
    background: var(--bg);
    border: 1px solid var(--edge);
    box-shadow: 0 18px 50px #0005;
    overflow-wrap: anywhere;
    animation: appear 0.14s;
  }
  .hover > :global(.picture) {
    border-radius: 12px;
  }
  strong {
    display: block;
    margin: 12px 0 6px;
    font-weight: 550;
  }
  p {
    font-size: 14px;
    display: -webkit-box;
    -webkit-box-orient: vertical;
    line-clamp: 5;
    -webkit-line-clamp: 5;
    overflow: hidden;
  }
  small {
    display: block;
    margin-top: 8px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  @keyframes appear {
    from { opacity: 0; }
  }
</style>
