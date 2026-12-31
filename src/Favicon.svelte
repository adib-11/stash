<script module lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { SvelteMap } from "svelte/reactivity";

  // Icons come from the local library. Stash stores them while it loads a page's preview.
  const icons = new SvelteMap<string, string>();
  const asked = new Set<string>();
  let waiting = new Set<string>();
  function want(domain: string, revision: number) {
    // Ask again after a page of this site was processed.
    const key = domain + "/" + revision;
    if (!domain || icons.has(domain) || asked.has(key)) return;
    asked.add(key);
    if (!waiting.size) requestAnimationFrame(async () => {
      const domains = [...waiting].slice(0, 100);
      waiting = new Set();
      try {
        for (const [name, image] of await invoke<[string, string][]>("icons", { domains })) icons.set(name, image);
      } catch {
        // The icon for the kind of link stays.
      }
    });
    waiting.add(domain);
  }
</script>

<script lang="ts">
  import { AtSign, Code, Globe, Play } from "@lucide/svelte";
  let { item }: { item: { domain: string; kind: string; revision: number } } = $props();
  $effect(() => want(item.domain, item.revision));
  const image = $derived(icons.get(item.domain));
</script>

{#if image}<img class="favicon" src={image} alt="" width="16" height="16" />
{:else if item.kind === "Video"}<Play />
{:else if item.kind === "Post"}<AtSign />
{:else if item.kind === "Code"}<Code />
{:else}<Globe />{/if}

<style>
  .favicon {
    border-radius: 3px;
    flex-shrink: 0;
  }
</style>
