<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  type Source = {id:number; url:string; title:string; field:string; date:number; excerpt:string};
  type Response = {sources:Source[]; draft:{answer:string;sources:number[]}|null};
  let {ids, ready, customReady, inspect}: {ids:number[];ready:boolean;customReady:boolean;inspect:(id:number)=>void} = $props();
  let question=$state("");
  let model=$state("none");
  let generate=$derived(model!=="none");
  let pending=$state(false);
  let error=$state("");
  let result=$state.raw<Response>();
  async function ask(){
    if (pending || !question.trim()) return;
    result=undefined;
    pending=true;
    error="";
    try {result=await invoke<Response>("research",{ids,question,generate,custom:model==="research"});}
    catch(e){error=String(e);}
    finally {pending=false;}
  }
</script>

<p>Search descriptions, notes, highlights and the latest reader copies in {ids.length} selected saves. Private addresses are excluded. Everything stays on this device.</p>
<form onsubmit={(event)=>{event.preventDefault();ask();}}>
  <label>Question
    <input maxlength="300" required bind:value={question} disabled={pending}
      oninput={()=>result=undefined} placeholder="How did the budget change?" />
  </label>
  {#if ready || customReady}
    <label>Answer mode
      <select bind:value={model} disabled={pending} onchange={()=>result=undefined}>
        <option value="none">Saved passages only</option>
        {#if ready}<option value="qwen">Draft with local Qwen</option>{/if}
        {#if customReady}<option value="research">Draft with research.gguf</option>{/if}
      </select>
    </label>
  {/if}
  <button class="primary" disabled={pending||!question.trim()}>{pending?"Checking sources…":"Find evidence"}</button>
</form>
{#if error}<p role="alert">{error}</p>{/if}
{#if result}
  {#if result.draft}
    <h3>Generated answer</h3>
    <p>{result.draft.answer}</p>
    <small>Verify against the cited passages</small>
    {#each result.draft.sources as number}
      <button class="ghost" onclick={()=>document.getElementById("source-"+number)?.focus()}>[{number}]</button>
    {/each}
  {:else if !result.sources.length}
    <p role="status">Insufficient evidence. Try a phrase from the saved text or select other sources.</p>
  {:else if generate}
    <p role="status">No answer with valid citations was returned. Review the saved passages below.</p>
  {/if}
  {#if result.sources.length}<h3>Saved passages</h3>{/if}
  {#each result.sources as row,i}
    <article>
      <button class="option" id={"source-"+(i+1)} onclick={()=>inspect(row.id)}>[{i+1}] {row.title || row.url}</button>
      <small>{row.field} · {row.field==="Reader copy"?"Captured":"Saved"} {new Date(row.date*1000).toLocaleDateString()}</small>
      <blockquote>{row.excerpt}</blockquote>
      <button class="ghost" type="button" onclick={async()=>{
        error="";
        try {await invoke("visit",{url:row.url});} catch(e){error=String(e);}
      }}>Open original · {row.url}</button>
    </article>
  {/each}
{/if}
<style>
  article { margin-block:16px; overflow-wrap:anywhere; }
  .option { text-align:left; }
</style>
