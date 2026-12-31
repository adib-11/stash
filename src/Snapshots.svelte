<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { onMount } from "svelte";
  type Plan = {
    days:number; keep:number; incremental:boolean; next:number|null; folder:string; error:string;
    entries:{name:string; at:number; count:number; present:boolean; incremental:boolean}[];
  };
  let { restore }:{restore:(name:string)=>void} = $props();
  let plan = $state.raw<Plan>();
  let days = $state(0);
  let keep = $state(7);
  let incremental = $state(false);
  let pending = $state(false);
  let message = $state("");
  const stamp = (seconds:number) => new Date(seconds*1000).toLocaleString();

  async function update(save:boolean) {
    pending = true;
    message = "";
    try {
      plan = await invoke<Plan>("snapshot_settings",{schedule:save?[days,keep]:null,incremental:save?incremental:null});
      days = plan.days;
      keep = plan.keep;
      incremental = plan.incremental;
      if (save) message = days ? "Schedule saved." : "Automatic backups are off. Existing copies are kept.";
    } catch(e) { message = String(e); }
    finally {pending = false;}
  }
  onMount(()=>{void update(false);});
</script>

<p>Stash checks for a due backup at launch and every 15 minutes while open. Each copy includes your saved links, notes and previews. Trash is excluded.</p>
{#if plan}
  <form onsubmit={event=>{event.preventDefault();void update(true);}}>
    <label>Automatic local backups
      <select bind:value={days}>
        <option value={0}>Off</option>
        <option value={1}>Daily</option>
        <option value={7}>Weekly</option>
      </select>
    </label>
    <label>Restore points to keep
      <input type="number" required min="2" max="30" bind:value={keep} />
    </label>
    <label class="incremental-option"><input type="checkbox" bind:checked={incremental} /> Use incremental backups</label>
    <small>Incremental backups share a full copy. After verification, Stash removes older files that no retained restore point needs. To move these backups, keep the whole library directory together, or export a standalone backup.</small>
    <p>These files are unencrypted and stored on this device. Keep an independent copy elsewhere in case this disk fails.</p>
    <small>{plan.folder}</small>
    <button class="primary" disabled={pending}>Save schedule</button>
    <button type="button" class="ghost" disabled={pending} onclick={()=>update(false)}>Refresh</button>
  </form>
  {#if plan.next}<p>Next eligible backup · {stamp(plan.next)}</p>{/if}
  {#if plan.error}<p role="alert">{plan.error}</p>{/if}
  <h3>Local copies</h3>
  {#each plan.entries as entry (entry.name)}
    <button class="option" disabled={pending || !entry.present} onclick={()=>restore(entry.name)}>
      {stamp(entry.at)} · {entry.count} links · {entry.incremental ? "Incremental" : "Full"} · {entry.present ? "Review" : "Missing"}
    </button>
  {:else}
    <small>No scheduled copies yet.</small>
  {/each}
{:else if !pending}
  <button class="ghost" onclick={()=>update(false)}>Try again</button>
{/if}
<p role="status">{pending ? "Checking backups…" : message}</p>

<style>
  select { display:block; margin-top:8px; }
  form { padding:12px 0; border-block:1px solid var(--edge); }
  small { overflow-wrap:anywhere; }
  .incremental-option { display:flex; align-items:center; gap:8px; }
  .incremental-option input { width:auto; margin:0; }
</style>
