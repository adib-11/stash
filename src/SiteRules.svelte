<script lang="ts">
  import { onMount } from "svelte";
  import { invoke } from "@tauri-apps/api/core";

  type Rule = [site:string, level:number];
  const names = ["", "No browser previews", "No automatic requests"];
  let rules = $state<Rule[]>([]);
  let site = $state("");
  let level = $state(1);
  let busy = $state(false);
  let error = $state("");
  let status = $state("");
  let input: HTMLInputElement;

  async function load(update: Rule | null = null) {
    busy = true;
    error = status = "";
    try {
      rules = await invoke<Rule[]>("enrichment_rules", { update });
      if (update) {
        status = update[1] ? "Website rule saved" : `Rule for ${update[0]} removed`;
        if (update[1]) site = "";
        // The Remove button that had focus is gone.
        input.focus();
      }
    } catch (e) { error = String(e); }
    finally { busy = false; }
  }
  onMount(() => { void load(); });
</script>

<section aria-label="Website rules">
  <h3>Website rules</h3>
  <p id="rule-help"><strong>No browser previews</strong> stops Stash from opening a site’s saved pages to take screenshots, but still downloads page details and preview images. <strong>No automatic requests</strong> stops those downloads and release checks too, so its links wait in the queue until you remove the rule.</p>
  <form onsubmit={e => { e.preventDefault(); if (!busy) void load([site, level]); }}>
    <label>Website
      <input bind:this={input} bind:value={site} required maxlength="2048" placeholder="example.org"
        autocapitalize="off" autocomplete="off" spellcheck="false" />
    </label>
    <label class="level">Limit
      <select bind:value={level} aria-describedby="rule-help">
        <option value={1}>{names[1]}</option>
        <option value={2}>{names[2]}</option>
      </select>
    </label>
    <button class="ghost" disabled={busy || !site.trim()}>Save rule</button>
  </form>
  {#if rules.length}
    <ul aria-label="Saved website rules">
      {#each rules as [name, limit] (name)}
        <li>
          <span>{name}<small>{names[limit]}</small></span>
          <button class="ghost" disabled={busy} aria-label={`Remove rule for ${name}`} onclick={() => load([name, 0])}>Remove</button>
        </li>
      {/each}
    </ul>
  {/if}
  <p role="status">{status}</p>
  {#if error}<p role="alert">{error}</p>{/if}
  <small>Rules match the saved address. Subdomains need their own rule, and links from other sites can still redirect to a limited one. Requests already running may finish. Opening a link yourself and browser extension screenshots are not affected.</small>
</section>
<style>
  section { border: 0; border-top: 1px solid currentColor; border-radius: 0; background: none; box-shadow: none; overflow: visible; margin-top: 1.4rem; padding-top: .8rem; }
  .level, li { display:flex; align-items:center; justify-content:space-between; gap:1rem }
  ul { list-style:none; margin:1rem 0; padding:0 }
  li { padding:.5rem 0 }
  li span { min-width:0; overflow-wrap:anywhere }
  li small { margin:0 }
</style>
