<script lang="ts">
  import { onMount } from "svelte";
  import { invoke } from "@tauri-apps/api/core";

  type Power = { paused: boolean; battery: boolean };
  let power = $state<Power>();
  let busy = $state(false);
  let error = $state("");

  async function update(change?: Partial<Power>) {
    if (busy) return;
    busy = true;
    try {
      power = await invoke<Power>("ai_power", change);
      error = "";
    } catch (e) {
      error = String(e);
    } finally {
      busy = false;
    }
  }
  onMount(() => { void update(); });
</script>

<section aria-label="Background AI" aria-busy={busy}>
  <h3>Background AI</h3>
  <p>Pausing stops automatic summaries and search indexing. You can still save links and search previously indexed content.</p>
  {#if power}
    <button class="option" aria-disabled={busy} onclick={() => update({ paused: !power?.paused })}>
      {power.paused ? "Resume background AI" : "Pause background AI"}
    </button>
    <label>
      <input type="checkbox" checked={power.battery} onchange={async e => {
        const box = e.currentTarget;
        await update({ battery: box.checked });
        box.checked = !!power?.battery;
      }} />
      Pause background AI on battery power
    </label>
    <p>Otherwise, background tasks use one CPU thread on battery power. Models unload after each batch or summary.</p>
  {/if}
  {#if error}<p role="alert">{error}</p>{/if}
</section>

<style>
  label { display: flex; align-items: center; gap: .6rem; margin: .8rem 0; }
  input { width: auto; }
</style>
