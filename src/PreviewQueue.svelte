<script lang="ts">
  import { onMount } from "svelte";
  import { invoke } from "@tauri-apps/api/core";

  type Queue = {
    limit:number; maximum:number; metadata:number; renders:number; total:number;
    paused:boolean; offline:boolean; onBattery:boolean; batteryPause:boolean;
  };
  type Change = { value?:number; paused?:boolean; battery?:boolean };
  let queue = $state<Queue>();
  let busy = $state(false);
  let error = $state("");
  let sequence = 0;
  const waiting = $derived(queue ? queue.metadata + queue.renders : 0);
  const status = $derived(
    !queue ? ""
    : queue.paused ? "Previews are paused."
    : queue.offline ? "Previews wait until network access resumes."
    : queue.onBattery && queue.batteryPause ? "Previews are paused on battery power."
    : !waiting ? "All previews are finished."
    : queue.onBattery ? "On battery power, pages load one at a time."
    : "Getting previews.",
  );
  async function refresh(change?:Change) {
    if (change && busy) return;
    const request = ++sequence;
    if (change) busy = true;
    try {
      const result = await invoke<Queue>("preview_queue", change);
      if (request === sequence) {
        queue = result;
        if (change) error = "";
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

<section aria-label="Background previews" aria-busy={busy}>
  <h3>Background previews</h3>
  <p role="status">{status}</p>
  {#if queue}
    {#if waiting}
      <progress aria-label="Finished previews" max={queue.total} value={queue.total - waiting}></progress>
    {/if}
    <p>{queue.metadata} awaiting page details · {queue.renders} awaiting browser previews</p>
    <button class="option" onclick={() => refresh({ paused: !queue?.paused })}>
      {queue.paused ? "Resume previews" : "Pause previews"}
    </button>
    <label>Simultaneous page downloads
      <select disabled={busy} value={queue.limit} onchange={async e => {
        const list = e.currentTarget;
        await refresh({ value: Number(list.value) });
        if (queue) list.value = String(queue.limit);
      }}>
        {#each Array(queue.maximum) as _, i}
          <option value={i+1}>{i+1}</option>
        {/each}
      </select>
    </label>
    <label>Pause on battery power
      <input type="checkbox" checked={queue.batteryPause} onchange={async e => {
        const box = e.currentTarget;
        await refresh({ battery: box.checked });
        box.checked = !!queue?.batteryPause;
      }} />
    </label>
    <p>Pausing lets active previews finish and lasts until you resume. Each website or image host gets one request at a time, and browser previews run one at a time. Links that you retry go first.</p>
  {/if}
  {#if error}<p role="alert">{error}</p>{/if}
</section>
<style>
  section { border-top: 1px solid currentColor; margin-top: 1.4rem; padding-top: .8rem; }
  label { display:flex; align-items:center; justify-content:space-between; gap:1rem; margin:.6rem 0 }
  select { padding:.35rem .6rem; border-radius:.5rem; font:inherit }
  input { width:auto }
  progress { width:100% }
</style>
