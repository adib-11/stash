<script lang="ts" module>
  export type UpdateStatus =
    | { status: "idle" | "checking" | "offline" | "failed" }
    | { status: "current"; version: string }
    | { status: "available"; version: string; notes: string; bytes?: number | null };
</script>

<script lang="ts">
  let { result, error, automatic, setAutomatic, check, open, defer }: {
    result: UpdateStatus;
    error: string;
    automatic: boolean;
    setAutomatic: (enabled: boolean) => void;
    check: () => void;
    open: (version: string) => void;
    defer: (version: string, skip: boolean) => void;
  } = $props();
  let available = $derived(result.status === "available" ? result : null);
</script>

<label>
  <input type="checkbox" checked={automatic}
    onchange={event => setAutomatic(event.currentTarget.checked)} />
  Check for updates automatically
</label>
<small>Stash checks its public release page on GitHub. Your library stays on this device.</small>
<p role="status">
  {#if result.status === "checking"}
    Checking for updates…
  {:else if result.status === "offline"}
    Stash is offline. Resume network access before checking for updates.
  {:else if result.status === "failed"}
    Could not check GitHub for updates. Try again later.
  {:else if result.status === "current"}
    Stash {result.version} is up to date.
  {:else if available}
    Stash {available.version} is available.
    {#if available.bytes}
      Installer size {new Intl.NumberFormat(undefined, { maximumFractionDigits: 1 }).format(available.bytes / 1_000_000)} MB.
    {/if}
  {/if}
</p>
{#if available}
  {#if available.notes}
    <details>
      <summary>Release notes</summary>
      <p class="notes">{available.notes}</p>
    </details>
  {/if}
  <div class="line">
    <button class="primary" onclick={() => open(available.version)}>View release on GitHub</button>
    <button class="ghost" onclick={() => defer(available.version, false)}>Remind Me Later</button>
    <button class="ghost" onclick={() => defer(available.version, true)}>Skip This Version</button>
  </div>
{:else}
  <button class="primary" disabled={result.status === "checking" || result.status === "offline"} onclick={check}>
    Check now
  </button>
{/if}
{#if error}<p role="alert">{error}</p>{/if}

<style>
  small { display: block; }
  .notes { white-space: pre-wrap; overflow-wrap: anywhere; }
  .line { flex-wrap: wrap; }
</style>
