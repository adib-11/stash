<script lang="ts">
  import { onMount } from "svelte";
  import { invoke } from "@tauri-apps/api/core";

  type Rule = [site:string, level:number];
  const names = ["Allow everything", "No browser previews", "No automatic requests"];
  let rules = $state<Rule[]>([]);
  // "*" is the default for websites without their own rule.
  const fallback = $derived(rules.find(([name]) => name === "*")?.[1] ?? 0);
  const sites = $derived(rules.filter(([name]) => name !== "*"));
  let site = $state("");
  let level = $state(1);
  let busy = $state(false);
  let error = $state("");
  let status = $state("");
  let input: HTMLInputElement;

  async function load(update: [site:string, level:number|null] | null = null) {
    busy = true;
    error = status = "";
    try {
      rules = await invoke<Rule[]>("enrichment_rules", { update });
      if (update) {
        const [name, limit] = update;
        status = name === "*" ? "Default saved" : limit === null ? `Rule for ${name} removed` : "Website rule saved";
        if (name !== "*") {
          if (limit !== null) site = "";
          // The Remove button that had focus is gone.
          input.focus();
        }
      }
    } catch (e) { error = String(e); }
    finally { busy = false; }
  }
  onMount(() => { void load(); });
</script>

<section aria-label="Website rules">
  <h3>Website rules</h3>
  <p id="rule-help"><strong>No browser previews</strong> stops Stash from opening a site’s saved pages to take screenshots, but still downloads page details and preview images. <strong>No automatic requests</strong> stops those downloads and release checks too. Stash then organizes those links on this device from the text it already has, and loads the rest if you lift the limit.</p>
  <label class="level">All other websites
    <select value={fallback} aria-describedby="rule-help"
      onchange={async e => {
        const select = e.currentTarget;
        await load(["*", Number(select.value) || null]);
        select.value = String(fallback);
      }}>
      {#each names as name, value}<option {value}>{name}</option>{/each}
    </select>
  </label>
  <form onsubmit={e => { e.preventDefault(); if (!busy) void load([site, level]); }}>
    <label>Website
      <input bind:this={input} bind:value={site} required maxlength="2048" placeholder="example.org"
        autocapitalize="off" autocomplete="off" spellcheck="false" />
    </label>
    <label class="level">Limit
      <select bind:value={level} aria-describedby="rule-help">
        {#each names as name, value}<option {value}>{name}</option>{/each}
      </select>
    </label>
    <button class="ghost" disabled={busy || !site.trim()}>Save rule</button>
  </form>
  {#if sites.length}
    <ul aria-label="Saved website rules">
      {#each sites as [name, limit] (name)}
        <li>
          <span>{name}<small>{names[limit]}</small></span>
          <button class="ghost" disabled={busy} aria-label={`Remove rule for ${name}`} onclick={() => load([name, null])}>Remove</button>
        </li>
      {/each}
    </ul>
  {/if}
  <p role="status">{status}</p>
  {#if error}<p role="alert">{error}</p>{/if}
  <small>A website’s own rule replaces the setting for all other websites. Rules match the saved address. Subdomains need their own rule. Stash checks server redirects before opening a preview. Other pages can still load content from a limited site. On Windows and Linux, page scripts can also redirect a preview there. A running browser preview stops, while other requests already running may finish. Opening a link yourself and browser extension screenshots are not affected.</small>
</section>
<style>
  section { border: 0; border-top: 1px solid currentColor; border-radius: 0; background: none; box-shadow: none; overflow: visible; margin-top: 1.4rem; padding-top: .8rem; }
  .level, li { display:flex; align-items:center; justify-content:space-between; gap:1rem }
  ul { list-style:none; margin:1rem 0; padding:0 }
  li { padding:.5rem 0 }
  li span { min-width:0; overflow-wrap:anywhere }
  li small { margin:0 }
</style>
