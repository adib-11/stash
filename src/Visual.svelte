<script lang="ts" generics="T extends {id:number;title:string;url:string;domain:string}">
  import { onMount } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import Picture from "./Picture.svelte";

  let {source, inspect, changed}: {source?:number; changed:()=>void; inspect:(item:T)=>void} = $props();
  type Counts = {total:number;legacy:number;processed:number;ready:number;checked:number;recognized:number;ocrAvailable:boolean;pictures:number;pictureAvailable:boolean};
  type Pass = "batch"|"ocr"|"picture";
  type Match = T & {palette:string[];evidence?:string;reasons:string[]};
  let stats = $state<Counts>();
  let color = $state("#527bc9");
  let description = $state("");
  let query = $state("");
  let screenshot = $state("");
  let pass = $state<Pass>("batch");
  let rows = $state.raw<Match[]>([]);
  let message = $state("");
  let indexing = $state(false);
  let searching = $state(false);
  let paused = false;
  let live = true;
  let progress = $state(0);

  const done = (counts:Counts) => ({batch:counts.processed-counts.legacy,ocr:counts.checked,picture:counts.pictures})[pass];

  async function status() {
    stats = await invoke<Counts>("visual_index",{action:"status",after:0});
    progress = done(stats);
  }
  onMount(() => {
    status().catch(e => message=String(e));
    return () => { live=false; };
  });

  async function index(action:Pass) {
    if (!stats) return;
    pass=action;
    progress=done(stats);
    indexing=true;
    paused=false;
    rows=[];
    message="";
    let after=0;
    try {
      while (live && !paused) {
        const step = await invoke<{count:number;after:number;done:boolean}>("visual_index",{action,after});
        progress+=step.count;
        if (step.done || !step.after) break;
        after=step.after;
      }
    } catch(e) { message=String(e); }
    finally {
      if (live) await status().catch(e => message=String(e));
      indexing=false;
      if (action!=="picture") changed();
    }
  }

  async function clear(action:"clear"|"clear_text"|"clear_picture") {
    searching=true;
    try {
      await invoke("visual_index",{action,after:0});
      rows=[];
      screenshot="";
      if (action!=="clear_picture") changed();
      message="";
      await status();
    } catch(e) {message=String(e);}
    finally {searching=false;}
  }

  async function search(find:{color?:number[];source?:number;picture?:string}, order:string) {
    searching=true;
    message="";
    rows=[];
    try {
      rows=await invoke<Match[]>("visual_search",{find:{...find,description,query,screenshot}});
      message=rows.length ? order : "No indexed previews match.";
    } catch(e) { message=String(e); }
    finally { searching=false; }
  }
  const byColor = () => search({color:[1,3,5].map(start => parseInt(color.slice(start,start+2),16))},"Closest palette colors to "+color);

  function choose(event:Event & {currentTarget:HTMLInputElement}) {
    const file=event.currentTarget.files?.[0];
    event.currentTarget.value="";
    if (!file) return;
    if (file.size>20_000_000) {message="Choose a picture smaller than 20 MB.";return;}
    const reader=new FileReader();
    reader.onload=() => search({picture:String(reader.result)},"Closest to "+file.name);
    reader.onerror=() => message="Unable to read this picture.";
    reader.readAsDataURL(file);
  }
</script>

<p>Index saved previews on this device to search by description, color, layout or a similar picture. Private addresses are excluded. Closing pauses after the current step. Run again to include new previews.</p>
{#if stats}
  <p role="status" aria-live={indexing ? "off" : "polite"}>{indexing && pass==="batch" ? progress : stats.processed} of {stats.total} previews checked{indexing ? "" : " · "+stats.ready+" ready"}</p>
  {#if stats.legacy && !indexing}
    <p>Choose Index previews again to add layout and lettering hints to {stats.legacy} older previews. Your existing search data stays available.</p>
  {/if}
  {#if stats.ready}
    <p>Optional: read screenshot text locally. This can include sensitive information. Indexed words appear in library searches and stay in the unencrypted library until cleared.</p>
    <p role="status" aria-live={indexing ? "off" : "polite"}>{indexing && pass==="ocr" ? progress : stats.checked} of {stats.ready} checked for text · {stats.recognized} with text</p>
    {#if !stats.ocrAvailable}<p>OCR unavailable. Requires the bundled Mac helper or Tesseract with English data on Windows or Linux.</p>{/if}
    {#if stats.pictureAvailable}
      <p>Optional: recognize objects and overall appearance with the models built into macOS. This adds object labels and another way to compare pictures.</p>
      <p role="status" aria-live={indexing ? "off" : "polite"}>{indexing && pass==="picture" ? progress : stats.pictures} of {stats.ready} checked for appearance</p>
    {/if}
  {/if}
  {#if indexing}
    <progress value={progress} max={Math.max(1,pass==="batch" ? stats.total : stats.ready)}></progress>
    <button class="ghost" onclick={() => paused=true}>Pause</button>
  {:else}
    <div class="actions">
      <button class="ghost" disabled={searching || !stats.total} onclick={()=>index("batch")}>Index previews</button>
      <button class="ghost" disabled={searching || !stats.processed} onclick={()=>clear("clear")}>Clear all visual data</button>
    </div>
    {#if stats.ready}
      <div class="actions">
        <button class="ghost" disabled={searching || !stats.ocrAvailable || stats.checked>=stats.ready} onclick={()=>index("ocr")}>Index screenshot text</button>
        <button class="ghost" disabled={searching || !stats.checked} onclick={()=>clear("clear_text")}>Clear screenshot text</button>
      </div>
      {#if stats.pictureAvailable || stats.pictures}
        <div class="actions">
          <button class="ghost" disabled={searching || !stats.pictureAvailable || stats.pictures>=stats.ready} onclick={()=>index("picture")}>Index appearance</button>
          <button class="ghost" disabled={searching || !stats.pictures} onclick={()=>clear("clear_picture")}>Clear appearance</button>
        </div>
      {/if}
    {/if}
  {/if}
  {#if stats.ready && !indexing}
    <form onsubmit={(e)=>{e.preventDefault();if(!searching)search({},description.trim() ? "Best matches for the description" : "Newest matches");}}>
      <small>Try sidebar, grid, split, centered, bold, serif, sans-serif, monospace or cursive. These are estimates from large shapes and lettering.</small>
      <label>Describe the page<input maxlength="256" placeholder="Blue sidebar with bold type" bind:value={description}/></label>
      {#if stats.recognized}
        <label>Words in screenshots<input maxlength="256" placeholder="Words to match before ranking by appearance" bind:value={screenshot}/></label>
      {/if}
      <label>Limit to matching saves<input placeholder="Keyword, site or tag" bind:value={query}/></label>
      <div class="actions">
        <button class="primary" disabled={searching}>Search</button>
        {#if source}<button class="ghost" type="button" disabled={searching} onclick={()=>search({source},"Closest to this preview")}>Match this preview</button>{/if}
        <input type="color" aria-label="Target color" bind:value={color}/>
        <button class="ghost" type="button" disabled={searching} onclick={byColor}>Match color</button>
      </div>
      <label>Match a picture from this device<input type="file" accept="image/png,image/jpeg,image/webp,image/gif" disabled={searching} onchange={choose}/></label>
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
      {#each row.reasons as reason}<small>{reason}</small>{/each}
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
