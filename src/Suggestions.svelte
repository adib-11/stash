<script lang="ts">
  import { preferences } from "./preferences";
  import { invoke } from "@tauri-apps/api/core";
  type Ideas = {
    topic: string;
    tags: string[];
    folders: string[];
    related: {id:number; label:string; url:string; duplicate:boolean}[];
    rule: string;
  };
  let {id, domain, folder, apply}: {
    id:number; domain:string; folder:string;
    apply:(field:"tags"|"collection"|"category", value:string) => void;
  } = $props();
  let ideas = $state.raw<Ideas>();
  let pending = $state(false);
  let error = $state("");
  let dismissed = $state(false);

  async function load() {
    pending = true;
    error = "";
    try {
      ideas = await invoke<Ideas>("suggestions",{id});
      dismissed = preferences.getItem("dismissIdeas." + id) === "yes";
    } catch(e) { error = String(e); }
    finally { pending = false; }
  }

  function toggle() {
    dismissed = !dismissed;
    if (dismissed) preferences.setItem("dismissIdeas." + id,"yes");
    else preferences.removeItem("dismissIdeas." + id);
  }

  async function rule(value:string) {
    if (!ideas || pending) return;
    pending = true;
    error = "";
    try {
      await invoke("filing_rule",{id, folder:value});
      ideas = {...ideas,rule:value};
    } catch(e) { error = String(e); }
    finally { pending = false; }
  }
</script>

<section aria-label="Local organization">
  {#if !ideas}
    <button type="button" class="ghost" disabled={pending} onclick={load}>Suggestions and site rules</button>
  {:else}
    {#if !dismissed}
      <strong>Suggestions</strong>
      <p>Based on saved text, site and similar titles. Review edits before saving.</p>
      <div class="actions">
        <button type="button" class="ghost" onclick={() => apply("category",ideas!.topic)}>Topic · {ideas.topic}</button>
        {#each ideas.tags as tag}
          <button type="button" class="ghost" onclick={() => apply("tags",tag)}>+ {tag}</button>
        {/each}
        {#each ideas.folders as name}
          <button type="button" class="ghost" onclick={() => apply("collection",name)}>Move to {name}</button>
        {/each}
      </div>
      {#each ideas.related as item}
        <details>
          <summary>{item.duplicate ? "Possible duplicate" : "Related"} · {item.label}</summary>
          <small>{item.url}</small>
        </details>
      {/each}
    {/if}
    <button type="button" class="ghost" onclick={toggle}>{dismissed ? "Show suggestions" : "Dismiss suggestions"}</button>
    <p role="status">New saves from {domain} without a collection · {ideas.rule || "No rule"}</p>
    <small>Rule changes take effect immediately.</small>
    <div class="actions">
      {#if folder && folder.trim() && folder.trim() !== ideas.rule}
        <button type="button" class="ghost" disabled={pending} onclick={() => rule(folder.trim())}>Always file in {folder}</button>
      {/if}
      {#if ideas.rule}
        <button type="button" class="ghost" disabled={pending} onclick={() => rule("")}>Remove rule</button>
      {/if}
    </div>
  {/if}
  {#if error}<p role="alert">{error}</p>{/if}
</section>

<style>
  section { overflow-wrap: anywhere; padding: 10px 0; border-block: 1px solid var(--edge); }
  summary { cursor: pointer; margin: 8px 0; }
  .actions { flex-wrap: wrap; }
</style>
