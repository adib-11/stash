<script lang="ts">
  import { onMount } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  type Version = {id:number; captured:number; bytes:number; pinned:boolean; text:string};
  type Report = {versions:Version[]; used:number; mib:number};
  let {id,title,highlights=[]}: {id:number;title:string;highlights?:{quote:string;annotation:string}[]} = $props();
  let report=$state.raw<Report>();
  let current=$state(0);
  let selected=$derived(report?.versions.find(row=>row.id===current));
  let budget=$state(128);
  let pending=$state(false);
  let confirmRemoval=$state(false);
  let error=$state("");
  let find=$state("");
  let parts=$derived(find.trim() && selected ? selected.text.split(find.trim()) : []);
  const stamp=(time:number)=>new Date(time*1000).toLocaleString();
  async function update(action:string,value=0){
    if(pending)return;
    pending=true;
    error="";
    try{
      const result=await invoke<Report>("reader_view",{id,action,value});
      report=result;
      budget=result.mib;
      if(!result.versions.some(row=>row.id===current)) current=result.versions[0]?.id ?? 0;
      confirmRemoval=false;
    }catch(e){error=String(e);}
    finally{pending=false;}
  }
  onMount(()=>{void update("view");});
</script>
{#if error}<p role="alert">{error}</p>{/if}
{#if report}
  <details open={!id}>
    <summary>Reader storage · {(report.used/1048576).toFixed(2)} of {report.mib} MiB</summary>
    <p>Text only, including versions in Trash. Each page can hold eight versions, up to 256 KiB each. Lowering the limit never deletes existing copies.</p>
    <form onsubmit={e=>{e.preventDefault();update("budget",budget);}}>
      <label>Text budget in MiB<input type="number" min="1" max="4096" required bind:value={budget}/></label>
      <button class="ghost" disabled={pending}>Set budget</button>
    </form>
  </details>
  {#if !id}
    <p>In the browser extension, right-click and choose Save article text offline. Confirm before saving content from a signed-in page. Search with has:reader or reader:keyword.</p>
  {:else if selected}
    <h3>{title}</h3>
    <label>Version
      <select bind:value={current} disabled={pending} onchange={()=>confirmRemoval=false}>
        {#each report.versions as v}<option value={v.id}>{stamp(v.captured)} · {Math.ceil(v.bytes/1024)} KiB {v.pinned?"· Pinned":""}</option>{/each}
      </select>
    </label>
    <div class="actions">
      <button class="ghost" disabled={pending} onclick={()=>update(selected!.pinned?"unpin":"pin",current)}>{selected.pinned?"Unpin":"Pin"}</button>
      {#if !selected.pinned}
        <button class="ghost" disabled={pending} onclick={()=>confirmRemoval=!confirmRemoval}>{confirmRemoval?"Cancel":"Remove version"}</button>
      {/if}
    </div>
    {#if confirmRemoval && !selected.pinned}
      <p>Permanently remove this copy from {stamp(selected.captured)}? This frees {selected.bytes} bytes from your text budget. The bookmark and notes stay.</p>
      <button class="primary" disabled={pending} onclick={()=>update("remove",current)}>Remove this copy</button>
    {/if}
    {#if highlights.length}
      <details>
        <summary>Highlights ({highlights.length})</summary>
        {#each highlights as h}
          <blockquote>{h.quote}</blockquote>
          {#if h.annotation}<p>{h.annotation}</p>{/if}
          {#if selected.text.includes(h.quote)}
            <button class="ghost" onclick={()=>find=h.quote}>Highlight in text</button>
          {:else}<small>No exact match in this version</small>{/if}
        {/each}
      </details>
    {/if}
    <label>Find exact text<input bind:value={find}/></label>
    {#if find.trim()}<small>{parts.length-1} matches</small>{/if}
    <article>{#if parts.length>1 && parts.length<=501}{#each parts as part,i}{#if i}<mark>{find.trim()}</mark>{/if}{part}{/each}{:else}{selected.text}{/if}</article>
  {:else}<p>No offline versions remain.</p>{/if}
{:else if pending}<p>Loading local text…</p>{/if}
<style>
  article {white-space:pre-wrap;overflow-wrap:anywhere;font-size:17px;line-height:1.65;margin-block:18px}
  summary {cursor:pointer}
  details {margin-block:12px}
</style>
