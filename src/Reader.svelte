<script lang="ts">
  import { onMount, tick } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import ArchivedFile from "./ArchivedFile.svelte";
  import Quote from "./Quote.svelte";
  import { matchingHighlights, locate, selectedPassage, type Highlight, type Passage } from "./highlights";
  type Version = {snapshot:string; id:number; captured:number; bytes:number; pinned:boolean; text:string; images:string[]; fileKind?:"pdf"|"screenshot"};
  type Report = {highlights:Highlight[]|null; versions:Version[]; used:number; mib:number};
  let {id,title,changed}: {id:number;title:string;changed:()=>void} = $props();
  let article=$state<HTMLElement>();
  let focus=$state<Passage>();
  let status=$state("");
  let report=$state.raw<Report>();
  let filter=$state("");
  let highlights=$derived(matchingHighlights(report?.highlights ?? [],filter)
    .map(h=>({h,original:locate(h,report?.versions ?? [])})));
  let current=$state(0);
  let selected=$derived(report?.versions.find(row=>row.id===current));
  let budget=$state(128);
  let pending=$state(false);
  let confirmRemoval=$state(false);
  let error=$state("");
  let find=$state("");
  let parts=$derived(find.trim() && selected ? selected.text.split(find.trim()) : []);
  const stamp=(time:number)=>new Date(time*1000).toLocaleString();
  function saveSelection(){
    const selection=selected && article && selectedPassage(article,selected);
    if(!selection){
      status="Select a passage in the article first.";
      return;
    }
    void update("highlight",current,selection);
  }
  async function reveal(version:Version, h:Highlight){
    current=version.id;
    confirmRemoval=false;
    find="";
    focus={start:h.start!,quote:h.quote,snapshot:version.snapshot};
    await tick();
    article?.querySelector("mark")?.scrollIntoView({block:"center"});
  }
  async function update(action:string,value=0,selection?:Passage){
    if(pending)return;
    pending=true;
    status="";
    error="";
    try{
      const result=await invoke<Report>("reader_view",{id,action,value,selection});
      report=result;
      budget=result.mib;
      if(!result.versions.some(row=>row.id===current)) current=result.versions[0]?.id ?? 0;
      confirmRemoval=false;
      if(action==="remove" || action==="highlight") {
        changed();
        focus=selection;
        if(selection){
          filter="";
          find="";
          window.getSelection()?.removeAllRanges();
          status="Highlight saved. Add an annotation in Edit resource.";
        }
      }
    }catch(e){error=String(e);}
    finally{pending=false;}
  }
  onMount(()=>{void update("view");});
</script>
{#if error && !selected}<p role="alert">{error}</p>{/if}
{#if report}
  <details open={!id}>
    <summary>Reader storage · {(report.used/1048576).toFixed(2)} of {report.mib} MiB</summary>
    <p>Includes versions in Trash. Each page can hold eight versions, each with up to 256 KiB of text and 512 KiB of encoded images. PDFs and full-page screenshots share a further 6 MB per link. Lowering the limit never deletes existing copies.</p>
    <form onsubmit={e=>{e.preventDefault();update("budget",budget);}}>
      <label>Reader budget in MiB<input type="number" min="1" max="4096" required bind:value={budget}/></label>
      <button class="ghost" disabled={pending}>Set budget</button>
    </form>
  </details>
  {#if !id}
    <p>In the browser extension, right-click and choose Save as → Reader for text or Complete for text and available images. Confirm before saving content from a signed-in page. Search with has:reader or reader:keyword.</p>
  {:else if selected}
    <h3>{title}</h3>
    <label>Version
      <select bind:value={current} disabled={pending} onchange={()=>{confirmRemoval=false; focus=undefined; status="";}}>
        {#each report.versions as v}<option value={v.id}>{v.fileKind==="pdf"?"PDF · ":v.fileKind?"Screenshot · ":""}{stamp(v.captured)} · {Math.ceil(v.bytes/1024)} KiB {v.pinned?"· Pinned":""}</option>{/each}
      </select>
    </label>
    <div class="actions">
      <button class="ghost" disabled={pending} onclick={()=>update(selected!.pinned?"unpin":"pin",current)}>{selected.pinned?"Unpin":"Pin"}</button>
      {#if !selected.pinned}
        <button class="ghost" disabled={pending} onclick={()=>confirmRemoval=!confirmRemoval}>{confirmRemoval?"Cancel":"Remove version"}</button>
      {/if}
    </div>
    {#if confirmRemoval && !selected.pinned}
      <p>Permanently remove this copy from {stamp(selected.captured)}? This frees {selected.bytes} bytes from your reader budget. The bookmark and notes stay. Highlights from this copy keep their context but become detached.</p>
      <button class="primary" disabled={pending} onclick={()=>update("remove",current)}>Remove this copy</button>
    {/if}
    {#if selected.fileKind}
      {#key current}
        <ArchivedFile {id} version={current} kind={selected.fileKind}/>
      {/key}
    {/if}
    {#if report.highlights?.length}
      <details>
        <summary>Highlights ({report.highlights.length})</summary>
        <label>Search quotes and annotations<input type="search" bind:value={filter}/></label>
        {#each highlights as {h,original}}
          <Quote highlight={h} />
          {#if h.annotation}<p>{h.annotation}</p>{/if}
          {#if original}
            <button class="ghost" disabled={pending} onclick={()=>reveal(original,h)}>
              {original.id===current?"Show passage":"Show in original copy"}
            </button>
          {:else if h.snapshot}
            {#if !h.detached}<small>Detached · Original passage unavailable</small>{/if}
          {:else if selected.text.includes(h.quote)}
            <button class="ghost" onclick={()=>{focus=undefined;find=h.quote}}>Highlight in text</button>
          {:else}<small>No exact match in this version</small>{/if}
        {:else}<p>No matching highlights.</p>{/each}
      </details>
    {/if}
    {#if selected.images.length}
      <details>
        <summary>Saved images ({selected.images.length})</summary>
        {#each selected.images as image,i}
          <img src={"data:image/jpeg;base64,"+image} loading="lazy" alt={`Saved illustration ${i+1}`} />
        {/each}
      </details>
    {/if}
    {#if !selected.fileKind}
    <label>Find exact text<input bind:value={find} oninput={()=>focus=undefined}/></label>
    {#if find.trim()}<small>{parts.length-1} matches</small>{/if}
    <div class="selection">
      <button class="primary" disabled={pending} onmousedown={e=>e.preventDefault()} onclick={saveSelection}>Highlight selection</button>
      <div role="status">{status || error}</div>
    </div>
    <article bind:this={article}>{#if focus && focus.snapshot===selected.snapshot}{selected.text.slice(0,focus.start)}<mark>{focus.quote}</mark>{selected.text.slice(focus.start+focus.quote.length)}{:else if parts.length>1 && parts.length<=501}{#each parts as part,i}{#if i}<mark>{find.trim()}</mark>{/if}{part}{/each}{:else}{selected.text}{/if}</article>
    {:else if error}<p role="alert">{error}</p>{/if}
  {:else}<p>No offline versions remain.</p>{/if}
{:else if pending}<p>Loading local text…</p>{/if}
<style>
  .selection {position:sticky;top:0;background:var(--bg);padding:8px 0;z-index:1;font-size:14px}
  article {user-select:text;white-space:pre-wrap;overflow-wrap:anywhere;font-size:17px;line-height:1.65;margin-block:18px}
  img {display:block;max-width:100%;margin-block:8px}
  summary {cursor:pointer}
  details {margin-block:12px}
</style>
