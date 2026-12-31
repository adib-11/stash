<script lang="ts" generics="T extends {id:number;title:string;url:string;domain:string}">
  import { onMount } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import Picture from "./Picture.svelte";

  let {source, inspect}: {source?:number; inspect:(item:T)=>void} = $props();
  type Counts = {total:number;processed:number;ready:number};
  type Match = T & {palette:string[]};
  let stats = $state<Counts>();
  let color = $state("#527bc9");
  let query = $state("");
  let rows = $state.raw<Match[]>([]);
  let message = $state("");
  let indexing = $state(false);
  let searching = $state(false);
  let paused = false;
  let live = true;
  let progress = $state(0);

  async function status() {
    stats = await invoke<Counts>("visual_index",{action:"status",after:0});
    progress = stats.processed;
  }
  onMount(() => {
    status().catch(e => message=String(e));
    return () => { live=false; };
  });

  async function index() {
    indexing=true;
    paused=false;
    rows=[];
    message="";
    let after=0;
    try {
      while (live && !paused) {
        const step = await invoke<{count:number;after:number;done:boolean}>("visual_index",{action:"batch",after});
        progress+=step.count;
        if (step.done || !step.after) break;
        after=step.after;
      }
      if (live) await status();
    } catch(e) { message=String(e); }
    finally { indexing=false; }
  }

  async function clear() {
    searching=true;
    try {
      await invoke("visual_index",{action:"clear",after:0});
      rows=[];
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
      rows=await invoke<Match[]>("visual_search",{source:similar?source:null,color:rgb,query});
      message=rows.length ? (similar ? "Closest layouts and colors" : "Closest palette colors to "+color) : "No indexed previews match.";
    } catch(e) { message=String(e); }
    finally { searching=false; }
  }
</script>

<p>Index saved previews on this device to compare colors and layouts. Private addresses are excluded. Close to pause. Run again to include new previews.</p>
{#if stats}
  <p role="status">{indexing ? progress : stats.processed} of {stats.total} previews checked{indexing ? "" : " · "+stats.ready+" ready"}</p>
  {#if indexing}
    <progress value={progress} max={Math.max(1,stats.total)}></progress>
    <button class="ghost" onclick={() => paused=true}>Pause</button>
  {:else}
    <div class="actions">
      <button class="ghost" disabled={searching || !stats.total} onclick={index}>Index previews</button>
      <button class="ghost" disabled={searching || !stats.processed} onclick={clear}>Clear visual index</button>
    </div>
  {/if}
  {#if stats.ready && !indexing}
    <form onsubmit={(e)=>{e.preventDefault();if(!searching)search(false);}}>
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
