<script module lang="ts">
  export type Scope = { project: string } | { smart: number };
  export function collectionTarget(name: string, scope: Scope | null) {
    return !scope ? `topic:${name}` : "project" in scope ? `project:${scope.project}` : `smart:${scope.smart}`;
  }
</script>

<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { tick } from "svelte";
  import { ChevronDown, ChevronUp, Pencil, Plus, X } from "@lucide/svelte";
  import { fields, fromText, statuses, toText, types, type Rule } from "./rules";
  type Rules = { any: boolean; groups: { any: boolean; rules: string[] }[] };
  type Smart = { id: number; name: string; rules: Rules; count: number | null };
  type Project = { path: string; name: string; count: number };
  let { groups, open, changed, say, expanded = $bindable() }: {
    groups: unknown; // A new list means the library changed.
    open: (name: string, scope: Scope) => void;
    changed: () => void;
    say: (message: string) => void;
    expanded: Set<string>;
  } = $props();

  let smart = $state.raw<Smart[]>([]);
  let children = $state.raw(new Map<string, Project[]>());
  let loaded = $state(false);
  let loading = $state(false);
  let loadError = $state("");
  let serial = 0;
  async function load() {
    const version = ++serial;
    loading = true;
    try {
      const found = await invoke<{ projects: [string, number][]; smart: Smart[] }>("collections");
      if (version !== serial) return;
      const next = new Map<string, Project[]>();
      for (const [path, count] of found.projects) {
        const cut = path.lastIndexOf(" / ");
        const parent = cut < 0 ? "" : path.slice(0, cut);
        const name = cut < 0 ? path : path.slice(cut + 3);
        const siblings = next.get(parent) ?? [];
        siblings.push({ path, name, count });
        next.set(parent, siblings);
      }
      children = next;
      smart = found.smart;
      loadError = "";
      loaded = true;
    } catch (e) {
      if (version === serial) loadError = String(e);
    } finally {
      if (version === serial) loading = false;
    }
  }
  let lastLoad: Promise<void> | undefined;
  $effect(() => { void groups; lastLoad = load(); });
  export const ready = () => lastLoad;

  function toggleProject(path: string, open: boolean) {
    if (expanded.has(path) === open) return;
    const next = new Set(expanded);
    if (open) next.add(path);
    else next.delete(path);
    expanded = next;
  }

  let working = $state(false);
  let error = $state("");
  let opener: HTMLElement | null = null;
  let addProject = $state<HTMLElement>();
  let addSmart = $state<HTMLElement>();
  const focus = (node: HTMLElement) => { node.focus(); };
  function begin() {
    error = "";
    opener = document.activeElement as HTMLElement | null;
  }
  async function finish(fallback?: HTMLElement) {
    editing = draft = null;
    error = "";
    await tick();
    (opener?.isConnected ? opener : fallback)?.focus();
  }
  async function run(command: string, args: Record<string, unknown>, done: string) {
    if (working) return false;
    working = true;
    error = "";
    try {
      await invoke(command, args);
      await load();
      say(done);
      return true;
    } catch (e) {
      error = String(e);
      return false;
    } finally { working = false; }
  }

  // The path being edited. An empty path is a new project.
  let editing = $state<string | null>(null);
  let path = $state("");
  function edit(from: string) {
    begin();
    draft = null;
    editing = path = from;
  }
  async function saveProject(to: string) {
    if (!await run("project_edit", { from: editing, to }, to ? "Project saved" : "Project removed")) return;
    changed();
    await finish(addProject);
  }
  async function move(project: Project, up: boolean, at: number, count: number) {
    const to = at + (up ? -1 : 1);
    if (to < 0 || to >= count) return;
    if (!await run("project_move", { path: project.path, up }, `${project.name} moved to ${to + 1} of ${count}`)) say(error);
  }

  type Draft = { id: number | null; name: string; any: boolean; groups: { any: boolean; rules: Rule[] }[] };
  let draft = $state<Draft | null>(null);
  let form = $state<HTMLFormElement>();
  let removing = $state(false);
  const blank = (): Rule => ({ field: "tag", value: "" });
  function compose(from?: Smart) {
    begin();
    editing = null;
    removing = false;
    draft = from
      ? { id: from.id, name: from.name, any: from.rules.any,
          groups: from.rules.groups.map(g => ({ any: g.any, rules: g.rules.map(fromText) })) }
      : { id: null, name: "", any: false, groups: [{ any: false, rules: [blank()] }] };
  }
  const rules = $derived<Rules | null>(draft && {
    any: draft.any,
    groups: draft.groups.map(g => ({ any: g.any, rules: g.rules.map(toText) })),
  });
  const complete = $derived(!!rules?.groups.every(g => g.rules.every(Boolean)));
  let matches = $state("");
  $effect(() => {
    void groups;
    const wanted = rules;
    if (!wanted) { matches = ""; return; }
    if (!complete) { matches = "Complete every rule to see matches."; return; }
    let current = true;
    const wait = setTimeout(async () => {
      let text: string;
      try {
        const count = await invoke<number>("smart_count", { rules: wanted });
        text = `${count} ${count === 1 ? "link matches" : "links match"} now`;
      } catch (e) { text = String(e); }
      if (current) matches = text;
    }, 450);
    return () => { current = false; clearTimeout(wait); };
  });
  // Added and removed rows would otherwise drop keyboard focus.
  async function focusIn(selector: string) {
    await tick();
    [...(form?.querySelectorAll<HTMLElement>(selector) ?? [])].at(-1)?.focus();
  }
  async function saveSmart() {
    if (!draft) return;
    if (await run("smart_save", { id: draft.id, name: draft.name, rules }, "Smart collection saved")) await finish(addSmart);
  }
  async function deleteSmart() {
    if (!removing) { removing = true; return; }
    if (await run("smart_delete", { id: draft?.id }, "Smart collection deleted. Its links were kept.")) await finish(addSmart);
  }
</script>

{#snippet joiner(label: string, any: boolean, set: (any: boolean) => void)}
  <select aria-label={label} value={any ? "any" : "all"} onchange={e => set(e.currentTarget.value === "any")}>
    <option value="all">All (AND)</option>
    <option value="any">Any (OR)</option>
  </select>
{/snippet}

{#snippet pathForm()}
  <form class="row" onsubmit={e => { e.preventDefault(); void saveProject(path); }}>
    <input aria-label="Project path" placeholder="Work / Reading" required maxlength="512" bind:value={path} {@attach focus} />
    <button class="primary" disabled={working}>Save</button>
    <button type="button" class="ghost" onclick={() => finish()}>Cancel</button>
    {#if error}<p role="alert">{error}</p>{/if}
  </form>
{/snippet}

{#snippet tree(parent: string)}
  <ul>
    {#each children.get(parent) ?? [] as project, i (project.path)}
      {const siblings = $derived(children.get(parent)?.length ?? 0)}
      {const inside = $derived(children.get(project.path)?.length ?? 0)}
      <li>
        <div class="row">
          <button class="name" data-collection-target={collectionTarget(project.path, { project: project.path })}
            onclick={() => open(project.path, { project: project.path })}>
            <strong>{project.name}</strong><small>{project.count} saved</small>
          </button>
          <button class="round" aria-label={`Move ${project.path} up`} aria-disabled={i === 0}
            onclick={() => move(project, true, i, siblings)}><ChevronUp /></button>
          <button class="round" aria-label={`Move ${project.path} down`} aria-disabled={i === siblings - 1}
            onclick={() => move(project, false, i, siblings)}><ChevronDown /></button>
          <button class="round" aria-label={`Rename or move ${project.path}`} onclick={() => edit(project.path)}><Pencil /></button>
        </div>
        {#if editing === project.path}
          {@render pathForm()}
          {#if !project.count && !inside}
            <button class="ghost" disabled={working} onclick={() => saveProject("")}>Remove empty project</button>
          {:else}
            <small>Links and subprojects move with it.</small>
          {/if}
        {/if}
        {#if inside}
          <details open={expanded.has(project.path)} ontoggle={e => toggleProject(project.path, e.currentTarget.open)}>
            <summary aria-label={`${inside} inside ${project.path}`}>{inside} inside</summary>
            {@render tree(project.path)}
          </details>
        {/if}
      </li>
    {/each}
  </ul>
{/snippet}

{#if loadError}
  <div class="empty">
    <p role="alert">Could not load projects and smart collections. {loadError}</p>
    <button class="ghost" aria-disabled={loading} onclick={() => { if (!loading) void load(); }}>
      Retry collections
    </button>
  </div>
{/if}
<section class="panel" aria-labelledby="smart-heading" aria-busy={loading}>
  <div class="row">
    <h2 id="smart-heading">Smart collections</h2>
    <button class="ghost" bind:this={addSmart} onclick={() => compose()}><Plus />New smart collection</button>
  </div>
  {#if draft}
    <form bind:this={form} aria-label="Smart collection" onsubmit={e => { e.preventDefault(); void saveSmart(); }}>
      <label>Name <input required maxlength="120" bind:value={draft.name} {@attach focus} /></label>
      {#if draft.groups.length > 1}
        <div class="row">Match {@render joiner("Match groups", draft.any, any => draft!.any = any)} of these groups</div>
      {/if}
      {#each draft.groups as group, g}
        <fieldset data-group={g}>
          <legend>Group {g + 1}</legend>
          <div class="row">Match {@render joiner(`Match rules in group ${g + 1}`, group.any, any => group.any = any)} of these rules</div>
          {#each group.rules as rule, r}
            {const label = $derived(`rule ${r + 1} in group ${g + 1}`)}
            <div class="row">
              <select class="field" aria-label={`Field, ${label}`} bind:value={rule.field} onchange={() => rule.value = ""}>
                {#each fields as [key, name]}<option value={key}>{name}</option>{/each}
              </select>
              {#if rule.field === "is" || rule.field === "type"}
                <select aria-label={`Value, ${label}`} required bind:value={rule.value}>
                  <option value="" disabled>Choose</option>
                  {#each rule.field === "is" ? statuses : types as value}
                    <option {value}>{value.replace("is:", "").replace(":", " ")}</option>
                  {/each}
                </select>
              {:else if rule.field === "after" || rule.field === "before"}
                <input type="date" aria-label={`Value, ${label}`} required bind:value={rule.value} />
              {:else}
                <input aria-label={`Value, ${label}`} required maxlength="180" bind:value={rule.value} />
              {/if}
              {#if group.rules.length > 1}
                <button type="button" class="round" aria-label={`Remove ${label}`} onclick={() => {
                  group.rules.splice(r, 1);
                  void focusIn(`[data-group="${g}"] .add`);
                }}><X /></button>
              {/if}
            </div>
          {/each}
          <div class="row">
            <button type="button" class="ghost add" aria-disabled={group.rules.length >= 20} onclick={() => {
              if (group.rules.length >= 20) return;
              group.rules.push(blank());
              void focusIn(`[data-group="${g}"] .field`);
            }}>Add rule</button>
            {#if draft.groups.length > 1}
              <button type="button" class="ghost" aria-label={`Remove group ${g + 1}`} onclick={() => {
                draft!.groups.splice(g, 1);
                void focusIn(".add-group");
              }}>Remove group</button>
            {/if}
          </div>
        </fieldset>
      {/each}
      <p role="status">{matches}</p>
      <small>New and edited links join or leave automatically. Dates use UTC.</small>
      {#if error}<p role="alert">{error}</p>{/if}
      <div class="row">
        <button type="button" class="ghost add-group" aria-disabled={draft.groups.length >= 10} onclick={() => {
          if (draft!.groups.length >= 10) return;
          draft!.groups.push({ any: false, rules: [blank()] });
          void focusIn(".field");
        }}>Add group</button>
        <button class="primary" disabled={working}>Save</button>
        <button type="button" class="ghost" onclick={() => finish()}>Cancel</button>
        {#if draft.id !== null}
          <button type="button" class="ghost" disabled={working} onclick={deleteSmart}>
            {removing ? "Confirm delete" : "Delete"}
          </button>
        {/if}
      </div>
    </form>
  {/if}
  <ul>
    {#each smart as row (row.id)}
      <li class="row">
        <button class="name" data-collection-target={collectionTarget(row.name, { smart: row.id })}
          onclick={() => open(row.name, { smart: row.id })}>
          <strong>{row.name}</strong><small>{row.count === null ? "Rules need editing" : `${row.count} matching`}</small>
        </button>
        <button class="round" aria-label={`Edit ${row.name}`} onclick={() => compose(row)}><Pencil /></button>
      </li>
    {:else}
      {#if !draft && loaded}<li><p>Save a set of filters here and matching links appear on their own.</p></li>{/if}
    {/each}
  </ul>
</section>

<section class="panel" aria-labelledby="projects-heading" aria-busy={loading}>
  <div class="row">
    <h2 id="projects-heading">Projects</h2>
    <button class="ghost" bind:this={addProject} onclick={() => edit("")}><Plus />New project</button>
  </div>
  {#if editing === ""}{@render pathForm()}{/if}
  {#if children.size}{@render tree("")}
  {:else if loaded}<p>Collections become projects. Use “ / ” to nest them, as in Work / Reading.</p>{/if}
</section>
<h2 class="all">All collections and topics</h2>

<style>
  .panel { padding: var(--panel-padding); margin-bottom: var(--section-gap); }
  h2 { font-size: 20px; margin-right: auto; }
  .all { margin: 26px 0 14px; }
  .row { display: flex; align-items: center; flex-wrap: wrap; gap: 8px; margin: 8px 0; }
  ul { list-style: none; margin: 0; padding: 0; }
  details { margin-left: 14px; padding-left: 12px; border-left: 1px solid var(--edge); }
  summary { cursor: pointer; color: var(--muted); font-size: 14px; }
  .name { flex: 1; min-width: 0; justify-content: space-between; padding: 8px; text-align: left; border-radius: 10px; }
  .name:hover { background: var(--soft); }
  .name strong { overflow-wrap: anywhere; font-weight: 500; min-width: 0; }
  .round { width: 36px; height: 36px; flex-shrink: 0; }
  [aria-disabled="true"] { opacity: .4; }
  form { margin: 12px 0; }
  fieldset { min-width: 0; margin: 12px 0; padding: 10px 14px; border: 1px solid var(--edge); border-radius: 14px; }
  input, select {
    font: inherit; padding: 8px; max-width: 100%; min-width: 0;
    color: var(--text); background: var(--bg); border: 1px solid var(--edge); border-radius: 8px;
  }
  .row > input { flex: 1 1 150px; }
</style>
