<script lang="ts">
  import type { Highlight } from "./highlights";
  let { highlight: h }: { highlight: Highlight } = $props();
</script>
<blockquote>{#if h.snapshot || h.prefix || h.suffix}<span>{h.prefix ?? ""}</span><mark>{h.quote}</mark><span>{h.suffix ?? ""}</span>{:else}{h.quote}{/if}</blockquote>
{#if h.snapshot}
  <small>{h.detached ? "Detached · " : ""}Offline copy · {new Date((h.snapshotCaptured ?? h.captured)*1000).toLocaleString()}<br/>{h.source ?? ""}</small>
{:else if h.source}
  <small>{h.source}</small>
{/if}
<style>
  span {color:var(--muted)}
</style>
