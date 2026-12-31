<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { onMount, tick } from "svelte";

  type Row = { id:number; title:string; url:string };
  type Stats = { count:number; mark:string; bytes:number; days:number; due:number; dueMark:string };
  type Result = { deleted:number; freed:number };
  let { restore, changed, busy = $bindable(false) }: {
    restore:(id:number)=>void; changed:(deleted:number)=>void; busy:boolean;
  } = $props();
  let rows = $state.raw<Row[]>([]), more = $state(false);
  let stats = $state.raw<Stats>(), days = $state(0);
  let pending = $state.raw<Row | "all" | "retention" | null>(null);
  let notice = $state(""), failure = $state("");
  let cancel = $state<HTMLButtonElement>(), period = $state<HTMLSelectElement>();
  const count = $derived(pending === "all" ? stats?.count : pending === "retention" ? stats?.due : 1);
  const size = (n:number) => n < 1024 ? n + " B" : n < 1048576 ? Math.round(n/1024) + " KB" : (n/1048576).toFixed(1) + " MB";

  async function load(append=false) {
    busy = true;
    failure = "";
    try {
      if (!append) {
        stats = await invoke<Stats>("trash_state",{days:0});
        days = stats.days;
      }
      const page = await invoke<Row[]>("discarded",{before:append ? rows.at(-1)?.id : null});
      rows = append ? [...rows,...page] : page;
      more = page.length === 50;
    } catch(e) { failure = String(e); }
    finally { busy = false; }
  }
  onMount(() => { void load(); });

  async function review(target:Row | "all" | "retention") {
    busy = true;
    notice = failure = "";
    try {
      if (target === "retention") stats = await invoke<Stats>("trash_state",{days});
      pending = target;
      busy = false;
      await tick();
      cancel?.focus();
    } catch(e) { failure = String(e); }
    finally { busy = false; }
  }
  async function confirmChange() {
    if (!pending || !stats || busy) return;
    busy = true;
    failure = "";
    try {
      const policy = pending === "retention";
      const result = policy
        ? await invoke<Result>("trash_retention",{days,seen:stats.dueMark})
        : await invoke<Result>("purge_trash",{id:typeof pending==="object" ? pending.id : null, seen:stats.mark});
      changed(result.deleted);
      pending = null;
      notice = (policy ? "Retention saved. " : "") + (result.deleted ? result.deleted + " permanently deleted. " +
        (result.freed ? size(result.freed) + " returned to disk." : "Freed space is available to the library.") : "");
      await load();
    } catch(e) { pending = null; failure = String(e); }
    finally { busy = false; }
  }
</script>

<p role="status">{notice}</p>
{#if failure}
  <p role="alert">{failure}</p>
  <button class="ghost" onclick={()=>load()}>Reload Trash</button>
{:else if pending}
  <p>{#if pending==="retention"}
      {days ? "Automatically delete links after " + days + " days in Trash?" : "Turn off automatic deletion?"}
    {:else if pending==="all"}Empty Trash?
    {:else}Permanently delete “{pending.title || pending.url}”?{/if}</p>
  {#if days && pending==="retention" || count}
    <p>{count} will be deleted permanently now. This cannot be undone. Offline copies still used by other links stay in the library.</p>
  {/if}
  <div class="actions">
    <button class="ghost" bind:this={cancel} disabled={busy} onclick={async ()=>{pending=null;await tick();period?.focus()}}>Cancel</button>
    <button class="primary" disabled={busy} onclick={confirmChange}>{pending==="retention" ? "Confirm retention" : "Delete permanently"}</button>
  </div>
{:else if stats}
  <p>{stats.count} in Trash · {size(stats.bytes)} in records and previews. Backups exclude Trash.</p>
  <label>Automatically delete after
    <select bind:this={period} bind:value={days} disabled={busy}>
      <option value={0}>Never</option>
      {#each [7,30,90,365] as n}<option value={n}>{n} days</option>{/each}
    </select>
  </label>
  <div class="actions">
    <button class="ghost" disabled={busy || days===stats.days} onclick={()=>review("retention")}>Review retention</button>
    <button class="ghost" disabled={busy || !stats.count} onclick={()=>review("all")}>Empty Trash</button>
  </div>
  {#each rows as row (row.id)}
    <div class="entry">
      <button class="option restore" disabled={busy} onclick={()=>restore(row.id)}>
        <span>{row.title || row.url}<small>{row.url}</small></span>Restore
      </button>
      <button class="ghost" disabled={busy} aria-label={"Delete permanently " + (row.title || row.url)} onclick={()=>review(row)}>Delete…</button>
    </div>
  {:else}
    <p>{busy ? "Loading…" : "Trash is empty."}</p>
  {/each}
  {#if more}<button class="ghost" disabled={busy} onclick={()=>load(true)}>Show more</button>{/if}
{:else}
  <p>Loading…</p>
{/if}

<style>
  .entry { display:flex; align-items:center; gap:8px; flex-wrap:wrap; }
  .restore { flex:1 1 225px; min-width:0; }
  .restore span { overflow-wrap:anywhere; min-width:0; }
  p:empty { margin:0; }
</style>
