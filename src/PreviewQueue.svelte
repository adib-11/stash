<script lang="ts">
  import { onMount } from "svelte";
  import { invoke } from "@tauri-apps/api/core";

  type Queue = { limit:number; maximum:number; metadata:number; renders:number };
  let queue = $state<Queue>();
  let busy = $state(false);
  let error = $state("");
  let sequence = 0;
  async function refresh(value:number|null = null) {
    const request = ++sequence;
    if (value !== null) busy = true;
    try {
      const result = await invoke<Queue>("preview_queue", { value });
      if (request === sequence) {
        queue = result;
        if (value !== null) error = "";
      }
    } catch (e) {
      if (request === sequence) error = String(e);
    } finally {
      if (request === sequence) busy = false;
    }
  }
  onMount(() => {
    void refresh();
    const timer = setInterval(() => { if (!busy && !document.hidden) void refresh(); }, 3000);
    return () => clearInterval(timer);
  });
</script>

<section aria-label="Background previews">
  <h3>Background previews</h3>
  {#if queue}
    <p>{queue.metadata} awaiting page details · {queue.renders} awaiting browser previews</p>
    <label>Simultaneous page downloads
      <select disabled={busy} value={queue.limit} onchange={e => refresh(Number(e.currentTarget.value))}>
        <option value={0}>Paused</option>
        {#each Array(queue.maximum) as _, i}
          <option value={i+1}>{i+1}</option>
        {/each}
      </select>
    </label>
    <p>Pausing lets active previews finish. Browser previews run one at a time. Offline mode pauses both queues regardless of this setting.</p>
  {/if}
  {#if error}<p role="alert">{error}</p>{/if}
</section>
<style>
  section { border-top: 1px solid currentColor; margin-top: 1.4rem; padding-top: .8rem; }
  label { display:flex; align-items:center; justify-content:space-between; gap:1rem }
  select { padding:.35rem .6rem; border-radius:.5rem; font:inherit }
</style>
