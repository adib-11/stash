<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { onMount } from "svelte";
  import { highlight, releaseStatus, type Notes, type Release } from "./developer";
  let { id, saved, offline, changed }: {
    id:number; saved:boolean; offline:boolean; changed:()=>void
  } = $props();
  type Info = { notes:Notes|null; release:Release|null; service:string|null };
  let info = $state.raw<Info>();
  let draft = $state<Notes>();
  let pending = $state(false);
  let checking = $state(false);
  let request = 0;
  let error = $state("");
  let copied = $state(false);
  let notes = $derived(info?.notes);
  let release = $derived(info?.release);
  let status = $derived(info?.notes && releaseStatus(info.notes, info.release ?? {},Date.now()/1000));
  const date = (time:number) => new Date(time*1000).toLocaleString();

  function edit() {
    draft = info?.notes ? {...info.notes} : {code:"", language:"", version:"", days:0};
  }
  async function load(notes:Notes|null=null, dismiss:string|null=null) {
    if (pending) return;
    const ticket = ++request;
    pending = true;
    error = "";
    try {
      info = await invoke<Info>("developer_info",{id,notes,dismiss,refresh:false});
      if (notes) {
        changed();
        copied = false;
        draft = undefined;
      }
      if (!info.notes) edit();
      if (!offline && !dismiss && info.notes?.days && !checking) {
        checking = true;
        // Keep local code and the last known release accessible while online checks run.
        invoke<Info>("developer_info",{id,notes:null,dismiss:null,refresh:true})
          .then(result => { if (ticket === request) info = result; })
          .catch(e => error = String(e))
          .finally(() => checking = false);
      }
    } catch(e) { error = String(e); }
    finally { pending = false; }
  }
  async function copy(code:string) {
    try { await navigator.clipboard.writeText(code); copied = true; }
    catch { error = "Copy failed. Select the snippet to copy it manually."; }
  }
  onMount(() => { if (saved) void load(); });
</script>

<details open={saved} ontoggle={e => { if (e.currentTarget.open && !info) void load(); }}>
  <summary>Code and versions</summary>
  {#if draft}
    <form onsubmit={e=>{e.preventDefault(); if(draft) void load(draft);}}>
      <label>Snippet · up to 32 KiB
        <textarea spellcheck="false" rows="6" bind:value={draft.code}></textarea>
      </label>
      <div class="fields">
        <label>Language<input placeholder="TypeScript" bind:value={draft.language}/></label>
        <label>Pinned version<input placeholder="v1.0.0" bind:value={draft.version}/></label>
      </div>
      {#if info?.service}
        <label>Check for releases when opened
          <select bind:value={draft.days}>
            <option value={0}>Off</option>
            <option value={1}>Once a day</option>
            <option value={7}>Once a week</option>
          </select>
        </label>
        <small>When enabled, Stash requests {info.service} while online. Your code stays local.</small>
      {/if}
      <div class="actions">
        <button class="primary" disabled={pending}>Save developer notes</button>
        <button class="ghost" type="button" disabled={pending} onclick={()=>draft=undefined}>Cancel</button>
      </div>
    </form>
  {:else if info}
    {#if notes}
      {#if notes.version}<p>Pinned · {notes.version}</p>{/if}
      {#if notes.days}
        <small>Checks on open · {notes.days === 1 ? "daily" : "weekly"}
          {offline ? " · offline" : checking ? " · checking…" : ""}
          {release?.checked ? " · checked " + date(release.checked) : ""}
          {status?.stale ? " · stale or unchecked" : ""}
        </small>
        {#if release?.error}
          <p>{release.error}{release.retry ? " · retry on open after " + date(release.retry) : ""}</p>
        {/if}
        {#if release?.latest}
          <p>{status?.alert ? "Release to review" : "Last known release"} · {release.latest}</p>
          {#if status?.alert}
            <button class="ghost" disabled={pending} onclick={()=>load(null,release.latest)}>Dismiss this release</button>
          {/if}
        {/if}
      {/if}
      {#if notes.code}
        <small>{notes.language || "Code"}</small>
        <pre><code>{#each highlight(notes.code) as part}<span class={part.kind}>{part.text}</span>{/each}</code></pre>
        <button class="ghost" onclick={()=>copy(notes.code)}>{copied ? "Copied" : "Copy code"}</button>
      {/if}
    {/if}
    <button class="ghost" onclick={edit}>Edit developer notes</button>
  {:else if pending}
    <p>Loading code…</p>
  {/if}
  {#if error}<p role="alert">{error}</p>{/if}
</details>

<style>
  details { padding:12px 0; margin:12px 0; border-block:1px solid var(--edge); }
  summary { cursor:pointer; font-weight:600; }
  .fields { display:grid; grid-template-columns:1fr 1fr; gap:10px; }
  .fields label { margin-top:0; min-width:0; }
  select { display:block; margin-top:8px; }
  textarea, pre { font:13px/1.6 ui-monospace,monospace; tab-size:2; }
  pre { background:#18212b; color:#edf4fc; padding:14px; border-radius:10px; max-height:320px; overflow:auto; }
  pre .string { color:#bce7a7; }
  pre .number { color:#f8c893; }
  pre .keyword { color:#a1cfff; }
  pre .comment { color:#abb9c9; }
  .actions { flex-wrap:wrap; }
</style>
