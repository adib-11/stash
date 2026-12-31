<script lang="ts" module>
  export type UpdateStatus =
    | { status: "idle" | "checking" | "offline" | "failed" }
    | { status: "current"; version: string }
    | { status: "available"; version: string; notes: string; bytes?: number | null; installable?: boolean };
</script>

<script lang="ts">
  let { result, error, automatic, setAutomatic, check, open, defer, install, installing, installed, progress, restart, restarting }: {
    result: UpdateStatus;
    error: string;
    automatic: boolean;
    setAutomatic: (enabled: boolean) => void;
    check: () => void;
    open: (version: string) => void;
    defer: (version: string, skip: boolean) => void;
    install: (version: string) => void;
    installing: boolean;
    installed: string;
    restart: () => void;
    restarting: boolean;
    progress: { received: number; total: number | null } | null;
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
  {#if installed}
    Stash {installed} is ready. Restart Stash to finish the update.
  {:else if installing}
    {#if !progress}
      Preparing the signed update…
    {:else if progress.received === progress.total}
      Verifying and installing the update…
    {:else}
      Downloading the update…
    {/if}
  {:else if result.status === "checking"}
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
{#if installed}
  <button class="primary" disabled={restarting} onclick={restart}>{restarting ? "Restarting…" : "Restart Stash"}</button>
{/if}
{#if installing && progress}
  <progress aria-label="Update download progress" max={progress.total ?? 1}
    value={progress.total ? progress.received : undefined}></progress>
{/if}
{#if available && !installed}
  {#if available.notes}
    <details>
      <summary>Release notes</summary>
      <p class="notes">{available.notes}</p>
    </details>
  {/if}
  <div class="line">
    {#if available.installable}
      <button class="primary" disabled={installing} onclick={() => install(available.version)}>Download and install</button>
    {/if}
    {#if !available.installable || error}
      <button class="ghost" disabled={installing} onclick={() => open(available.version)}>View release on GitHub</button>
    {/if}
    <button class="ghost" disabled={installing} onclick={() => defer(available.version, false)}>Remind Me Later</button>
    <button class="ghost" disabled={installing} onclick={() => defer(available.version, true)}>Skip This Version</button>
  </div>
{:else if !installed && !installing}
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
