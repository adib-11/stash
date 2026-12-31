<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { onMount } from "svelte";
  let {id,version,kind}:{id:number; version:number; kind:"pdf"|"screenshot"}=$props();
  let current=$state(1);
  let page=$state(1);
  let picture=$state("");
  let full=$state(false);
  let pending=$state(false);
  let status=$state("");
  async function load(n:number){
    if(pending || !Number.isInteger(n) || n<1 || n>100000)return;
    pending=true;
    status="";
    try{
      picture=await invoke<string>("reader_page",{id,version,page:n});
      page=current=n;
    }catch(e){
      status=String(e);
      page=current;
    }finally{pending=false;}
  }
  async function save(){
    pending=true;
    try{
      status=await invoke<boolean>("export_pdf",{id,version})?"Saved a copy.":"";
    }catch(e){status=String(e);}
    finally{pending=false;}
  }
  onMount(()=>{void load(1);});
</script>
{#if kind==="pdf"}
  <form onsubmit={e=>{e.preventDefault();void load(page);}}>
    <button type="button" class="ghost" disabled={pending || current===1} onclick={()=>load(current-1)}>Previous</button>
    <label>Page <input type="number" required min="1" max="100000" bind:value={page} /></label>
    <button class="ghost" disabled={pending}>Go</button>
    <button type="button" class="ghost" disabled={pending || current===100000} onclick={()=>load(current+1)}>Next</button>
  </form>
  <button class="ghost" disabled={pending} onclick={save}>Export original PDF…</button>
  <small>Exported files may contain active content. Only open documents from sources you trust.</small>
{/if}
<p role="status">{pending?"Loading…":status}</p>
{#if picture}
  <button class="ghost" aria-pressed={full} onclick={()=>full=!full}>{full?"Fit to width":"Actual size"}</button>
  <div>
    <img class={full?"full":""} src={picture} alt={kind==="pdf"?`Archived PDF page ${current}`:"Full-page screenshot"} />
  </div>
{/if}
<style>
  form {display:flex;flex-wrap:wrap;align-items:center;gap:4px;margin-block:8px}
  input {width:6em}
  div {overflow:auto;max-height:65vh;margin-block:8px}
  img {display:block;max-width:100%}
  img.full {max-width:none}
</style>
