<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { Lock, Plus } from "@lucide/svelte";
  import { onDestroy, tick } from "svelte";

  type Entry = { collection: string; title: string; url: string; notes: string };
  type Library = { revision: string; items: Entry[] };
  let { lock }: { lock: () => void } = $props();
  let exists = $state<boolean>();
  let passphrase = $state(""), confirmation = $state("");
  let library = $state.raw<Library>();
  let query = $state(""), limit = $state(50);
  let draft = $state<Entry>(), index = $state(-1), removing = $state(false);
  let error = $state(""), notice = $state(""), busy = $state(false);
  let first = $state<HTMLInputElement>();
  let cancelButton = $state<HTMLButtonElement>();
  let disposed = false;

  const matches = $derived.by(() => {
    const term = query.trim().toLowerCase();
    return (library?.items ?? []).map((item, i) => ({ item, i }))
      .filter(({ item }) => !term || Object.values(item).some(value => value.toLowerCase().includes(term)));
  });

  onDestroy(() => {
    disposed = true;
    passphrase = confirmation = query = "";
    draft = library = undefined;
  });

  async function focusFirst() {
    await tick();
    if (!disposed) (first ?? cancelButton)?.focus();
  }

  async function check() {
    error = "";
    try {
      const found = await invoke<boolean>("private_status");
      if (disposed) return;
      exists = found;
      await focusFirst();
    } catch {
      error = "Couldn’t check private collections. Check access to your library and try again.";
    }
  }
  void check();

  async function unlock(event: SubmitEvent) {
    event.preventDefault();
    if (busy || exists === undefined) return;
    if (Array.from(passphrase.trim()).length < 12 || Array.from(passphrase).length > 1024) {
      error = "Use 12–1,024 characters, with at least 12 excluding surrounding spaces.";
      return;
    }
    if (!exists && confirmation !== passphrase) {
      error = "The passphrases don’t match.";
      return;
    }
    busy = true;
    error = confirmation = "";
    try {
      const opened = exists
        ? await invoke<Library>("private_open", { passphrase })
        : { revision: await invoke<string>("private_save", { passphrase, revision: "", items: [] }), items: [] };
      if (disposed) return;
      library = opened;
    } catch (cause) {
      passphrase = "";
      error = typeof cause === "string" ? cause : "Couldn’t open private collections.";
    } finally {
      busy = false;
      await focusFirst();
    }
  }

  function edit(i: number, remove = false) {
    error = notice = "";
    index = i;
    removing = remove;
    draft = i < 0 ? { collection: "", title: "", url: "", notes: "" } : { ...library!.items[i] };
    void focusFirst();
  }

  function cancel() {
    draft = undefined;
    error = "";
    void focusFirst();
  }

  async function save(event: SubmitEvent) {
    event.preventDefault();
    if (busy || !library || !draft) return;
    const items = library.items.slice();
    if (removing) items.splice(index, 1);
    else {
      const entry = { ...draft, collection: draft.collection.trim(), url: draft.url.trim() };
      if (!entry.collection || !/^https?:\/\//i.test(entry.url)) {
        error = "Enter a collection and an HTTP or HTTPS URL.";
        return;
      }
      if (index < 0) items.unshift(entry);
      else items[index] = entry;
    }
    busy = true;
    error = "";
    try {
      const revision = await invoke<string>("private_save", { passphrase, revision: library.revision, items });
      if (disposed) return;
      library = { revision, items };
      query = "";
      limit = 50;
      notice = removing ? "Link removed." : "Link saved.";
      cancel();
    } catch (cause) {
      error = typeof cause === "string" ? cause : "Changes weren’t saved.";
    } finally {
      busy = false;
    }
  }

  async function copy(url: string) {
    try {
      await navigator.clipboard.writeText(url);
      notice = "URL copied to the system clipboard.";
    } catch {
      notice = "Couldn’t copy. Select the URL and copy it manually.";
    }
  }
</script>

{#if exists === undefined}
  {#if error}<button class="ghost" onclick={check}>Retry</button>
  {:else}<p role="status">Checking private collections…</p>{/if}
{:else if !library}
  <p>Private links stay out of library search, previews, AI and integrations. Closing this dialog locks them.</p>
  <p>Back up <code>private-collections.age</code> separately. Stash can’t recover a lost passphrase.</p>
  <form onsubmit={unlock} autocomplete="off">
    <label>Passphrase{exists ? "" : " (at least 12 characters)"}
      <input type="password" autocomplete="off" required disabled={busy} bind:this={first} bind:value={passphrase} />
    </label>
    {#if !exists}
      <label>Confirm passphrase
        <input type="password" autocomplete="off" required disabled={busy} bind:value={confirmation} />
      </label>
    {/if}
    <button class="primary" disabled={busy}>{busy ? "Working…" : exists ? "Unlock" : "Create private collections"}</button>
  </form>
{:else}
  <div class="line">
    <strong>{library.items.length} private {library.items.length === 1 ? "link" : "links"}</strong>
    <button class="ghost" onclick={lock}><Lock />Lock</button>
  </div>
  {#if draft}
    <form onsubmit={save} autocomplete="off" spellcheck="false" autocorrect="off" autocapitalize="off">
      {#if removing}
        <p>Remove <strong>{draft.title || draft.url}</strong> from {draft.collection}? This permanently deletes the private link without sending it to Trash.</p>
      {:else}
        <label>Collection<input required maxlength="120" disabled={busy} bind:this={first} bind:value={draft.collection} /></label>
        <label>URL<input required type="url" maxlength="4096" disabled={busy} bind:value={draft.url} /></label>
        <label>Title<input maxlength="512" disabled={busy} bind:value={draft.title} /></label>
        <label>Notes<textarea maxlength="16384" disabled={busy} bind:value={draft.notes}></textarea></label>
      {/if}
      <div class="actions">
        <button class="ghost" type="button" bind:this={cancelButton} disabled={busy} onclick={cancel}>Cancel</button>
        <button class="primary" disabled={busy}>{busy ? "Saving…" : removing ? "Remove permanently" : "Save private link"}</button>
      </div>
    </form>
  {:else}
    <label>Search private links
      <input autocomplete="off" spellcheck="false" autocorrect="off" autocapitalize="off"
        bind:this={first} bind:value={query} oninput={() => limit = 50} />
    </label>
    <button class="primary" onclick={() => edit(-1)}><Plus />Add private link</button>
    <div role="status">{notice}</div>
    {#each matches.slice(0, limit) as { item, i }}
      <section>
        <small>{item.collection}</small>
        {#if item.title}<strong>{item.title}</strong>{/if}
        <div>{item.url}</div>
        {#if item.notes}<div class="notes">{item.notes}</div>{/if}
        <div class="actions">
          <button class="ghost" onclick={() => copy(item.url)}>Copy URL</button>
          <button class="ghost" onclick={() => edit(i)}>Edit</button>
          <button class="ghost" onclick={() => edit(i, true)}>Remove</button>
        </div>
      </section>
    {:else}
      <p>{query ? "No matching links." : "Add a link to start a collection."}</p>
    {/each}
    {#if matches.length > limit}<button class="ghost" onclick={() => limit += 50}>Show more</button>{/if}
  {/if}
{/if}
{#if error}<p role="alert">{error}</p>{/if}

<style>
  section { border-top: 1px solid var(--edge); padding: 12px 0; }
  section small { margin: 0 0 6px; }
  .notes { white-space: pre-wrap; margin-top: 8px; }
  .actions { margin-top: 12px; }
  [role="status"] { margin: 12px 0; }
</style>
