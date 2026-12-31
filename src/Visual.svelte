<script lang="ts" generics="T extends {id:number;title:string;url:string;domain:string}">
  import { onMount } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import Picture from "./Picture.svelte";

  let {source, inspect}: {source?:number; inspect:(item:T)=>void} = $props();
  type Counts = {total:number;processed:number;ready:number;checked:number;recognized:number;ocrAvailable:boolean};
  type Match = T & {palette:string[];evidence?:string};
  let stats = $state<Counts>();
  let color = $state("#527bc9");
  let query = $state("");
  let screenshot = $state("");
  let reading = $state(false);
  let rows = $state.raw<Match[]>([]);
  let message = $state("");
  let indexing = $state(false);
  let searching = $state(false);
  let paused = false;
  let live = true;
  let progress = $state(0);

  async function status() {
    stats = await invoke<Counts>("visual_index",{action:"status",after:0});
    progress = reading ? stats.checked : stats.processed;
  }
  onMount(() => {
    status().catch(e => message=String(e));
    return () => { live=false; };
  });

  async function index(ocr:boolean) {
    if (!stats) return;
    reading=ocr;
    progress=ocr ? stats.checked : stats.processed;
    indexing=true;
    paused=false;
    rows=[];
    message="";
    let after=0;
    try {
      while (live && !paused) {
        const step = await invoke<{count:number;after:number;done:boolean}>("visual_index",{action:ocr?"ocr":"batch",after});
        progress+=step.count;
        if (step.done || !step.after) break;
        after=step.after;
      }
    } catch(e) { message=String(e); }
    finally {
      if (live) await status().catch(e => message=String(e));
      indexing=false;
    }
  }

  async function clear(textOnly:boolean) {
    searching=true;
    try {
      await invoke("visual_index",{action:textOnly?"clear_text":"clear",after:0});
      rows=[];
      screenshot="";
      message="";
      await status();
    } catch(e) {message=String(e);}
    finally {searching=false;}
  }

  async function search(similar:boolean) {
    searching=true;
    message="";
    rows=[];
    try {
      const rgb=[1,3,5].map(start => parseInt(color.slice(start,start+2),16));
      rows=await invoke<Match[]>("visual_search",{source:similar?source:null,color:rgb,query,screenshot});
      message=rows.length ? (similar ? "Closest layouts and colors" : "Closest palette colors to "+color) : "No indexed previews match.";
    } catch(e) { message=String(e); }
    finally { searching=false; }
  }
</script>

<p>Index saved previews on this device to compare colors and layouts. Private addresses are excluded. Closing pauses after the current step. Run again to include new previews.</p>
{#if stats}
  <p role="status" aria-live={indexing ? "off" : "polite"}>{indexing && !reading ? progress : stats.processed} of {stats.total} previews checked{indexing ? "" : " · "+stats.ready+" ready"}</p>
  {#if stats.ready}
    <p>Optional: read screenshot text locally. This can include sensitive information. Text stays in the unencrypted library until cleared.</p>
    <p role="status" aria-live={indexing ? "off" : "polite"}>{indexing && reading ? progress : stats.checked} of {stats.ready} checked for text · {stats.recognized} with text</p>
    {#if !stats.ocrAvailable}<p>OCR unavailable. Requires the bundled Mac helper or Tesseract with English data on Windows or Linux.</p>{/if}
  {/if}
  {#if indexing}
    <progress value={progress} max={Math.max(1,reading ? stats.ready : stats.total)}></progress>
    <button class="ghost" onclick={() => paused=true}>Pause</button>
  {:else}
    <div class="actions">
      <button class="ghost" disabled={searching || !stats.total} onclick={()=>index(false)}>Index previews</button>
      <button class="ghost" disabled={searching || !stats.processed} onclick={()=>clear(false)}>Clear visual index &amp; text</button>
    </div>
    {#if stats.ready}
      <div class="actions">
        <button class="ghost" disabled={searching || !stats.ocrAvailable || stats.checked>=stats.ready} onclick={()=>index(true)}>Index screenshot text</button>
        <button class="ghost" disabled={searching || !stats.checked} onclick={()=>clear(true)}>Clear screenshot text</button>
      </div>
    {/if}
  {/if}
  {#if stats.ready && !indexing}
    <form onsubmit={(e)=>{e.preventDefault();if(!searching)search(false);}}>
      {#if stats.recognized}
        <label>Words in screenshots<input maxlength="256" placeholder="Words to match before ranking by appearance" bind:value={screenshot}/></label>
      {/if}
      <label>Limit to matching saves<input placeholder="Keyword, site or tag" bind:value={query}/></label>
      <div class="actions">
        <input type="color" aria-label="Target color" bind:value={color}/>
        <button class="primary" disabled={searching}>Match color</button>
        {#if source}<button class="ghost" type="button" disabled={searching} onclick={()=>search(true)}>Match this preview</button>{/if}
      </div>
    </form>
  {/if}
{/if}
<p role="status">{message}</p>
{#each rows as row (row.id)}
  <button class="option result" onclick={()=>inspect(row)}>
    <span class="sample"><Picture item={row}/></span>
    <span>{row.title || row.url}
      <small>{row.domain}</small>
      {#if row.evidence}<small>Screenshot: {row.evidence}</small>{/if}
      <span class="chips" aria-label={row.palette.join(", ")}>
        {#each row.palette as hex}<span style:background={hex} title={hex}></span>{/each}
      </span>
    </span>
  </button>
{/each}

<style>
  input[type=color] {width:48px;height:40px;padding:3px;cursor:pointer}
  .result {text-align:left;overflow-wrap:anywhere}
  .result small {display:block}
  .sample {position:relative;flex:none;width:82px;height:56px;overflow:hidden;border-radius:7px}
  .sample :global(.picture) {position:absolute;inset:0;width:100%;height:100%}
  .sample :global(img) {width:100%;height:100%;object-fit:cover}
  .chips {display:flex;gap:3px;margin-top:5px}
  .chips span {width:26px;height:10px;border-radius:3px;border:1px solid var(--edge)}
</style>
