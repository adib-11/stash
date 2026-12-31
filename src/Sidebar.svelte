<script lang="ts">
  import { preferences } from "./preferences";
  import { PanelLeft } from "@lucide/svelte";
  import type { Component } from "svelte";

  let { tabs, tab, go }: {
    tabs: { label: string; icon: Component }[];
    tab: string;
    go: (label: string) => void;
  } = $props();

  const least = 150, most = 340;
  const clamp = (value: number) => Math.min(most, Math.max(least, Math.round(value)));
  let width = $state(clamp(Number(preferences.getItem("sidebarWidth")) || 200));
  let collapsed = $state(preferences.getItem("sidebar") === "collapsed");
  let element: HTMLElement;
  $effect(() => {
    preferences.setItem("sidebarWidth", String(width));
    preferences.setItem("sidebar", collapsed ? "collapsed" : "open");
  });

  function drag(event: PointerEvent) {
    if (event.currentTarget instanceof HTMLElement && event.currentTarget.hasPointerCapture(event.pointerId))
      width = clamp(event.clientX - element.getBoundingClientRect().left);
  }
  function resize(event: KeyboardEvent) {
    const next = { ArrowLeft: width - 10, ArrowRight: width + 10, Home: least, End: most }[event.key];
    if (next === undefined || event.altKey || event.ctrlKey || event.metaKey) return;
    event.preventDefault();
    width = clamp(next);
  }
</script>

<div class={["sidebar", { collapsed }]} bind:this={element} style:--sidebar={width + "px"}>
  <button class="fold" title={collapsed ? "Expand sidebar" : "Collapse sidebar"} aria-expanded={!collapsed}
    aria-controls="views" onclick={() => (collapsed = !collapsed)}><PanelLeft /></button>
  <nav id="views" aria-label="Library views">
    {#each tabs as t}<button title={t.label} aria-current={tab === t.label ? "page" : undefined}
        class={tab === t.label ? "active" : ""} onclick={() => go(t.label)}>
        <t.icon /><span>{t.label}</span>
      </button>{/each}
  </nav>
  {#if !collapsed}
    <!-- A focusable separator is a window splitter, which is a widget. -->
    <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
    <div class="splitter" role="separator" aria-orientation="vertical" aria-label="Sidebar width" aria-controls="views"
      aria-valuenow={width} aria-valuemin={least} aria-valuemax={most} tabindex="0"
      onkeydown={resize} onpointermove={drag}
      onpointerdown={(event) => event.currentTarget.setPointerCapture(event.pointerId)}></div>
  {/if}
</div>

<style>
  .sidebar {
    position: sticky;
    top: 18px;
    flex: 0 0 var(--sidebar);
    min-width: 0;
    padding-right: 12px;
  }
  .collapsed {
    flex-basis: 62px;
  }
  nav {
    flex-direction: column;
    align-items: stretch;
    border-radius: 26px;
    padding: 5px;
    gap: 2px;
  }
  nav button {
    justify-content: flex-start;
    padding: 0 14px;
  }
  nav span {
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .fold {
    width: 50px;
    height: 38px;
    margin-bottom: 6px;
    border-radius: 14px;
    color: var(--muted);
  }
  .splitter {
    position: absolute;
    inset: 0 2px 0 auto;
    width: 8px;
    border-radius: 4px;
    cursor: col-resize;
    touch-action: none;
  }
  .splitter:hover {
    background: var(--edge);
  }
  .splitter:focus-visible {
    outline: 2px solid var(--focus);
  }
  /* Keep the names for screen readers when only icons fit. */
  .collapsed nav span {
    position: absolute;
    width: 1px;
    height: 1px;
    clip-path: inset(50%);
  }
  .collapsed nav button {
    justify-content: center;
    padding: 0;
  }
  @media (max-width: 990px) {
    .sidebar {
      flex-basis: 62px;
    }
    .fold,
    .splitter {
      display: none;
    }
    nav span {
      position: absolute;
      width: 1px;
      height: 1px;
      clip-path: inset(50%);
    }
    nav button {
      justify-content: center;
      padding: 0;
    }
  }
  @media (max-width: 730px) {
    .sidebar {
      position: static;
      padding: 0;
    }
    nav {
      flex-direction: row;
    }
    nav button {
      flex: 1;
    }
  }
  /* A short window cannot show every view beside the cards. */
  @media (max-height: 460px) {
    .sidebar {
      position: static;
    }
  }
</style>
