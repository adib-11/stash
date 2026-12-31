<script lang="ts">
  import { preferences } from "./preferences";
  import { onMount } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import { ArrowLeft, Plus, Pin, Image, Trash2, Move, Presentation, Download, Columns2 } from "@lucide/svelte";
  import Picture from "./Picture.svelte";
  import { newBoard, readBoards, storageKey, addTiles, removeTile, move, resolveTiles, reviewed, sheet,
    tileWidth, tileHeight, maxX, maxY, type Board, type Tile, type Source } from "./boards";
  import { exportPNG } from "./boardExport";

  let { ids }: {ids:number[]} = $props();
  let boards = $state<Board[]>([]);
  let invalid = $state(false);
  try { boards = readBoards(preferences.getItem(storageKey)); }
  catch { invalid = true; }
  let unsaved = $state(false);
  $effect(() => {
    if (invalid) return;
    const data = JSON.stringify(boards);
    try { preferences.setItem(storageKey,data); unsaved = false; }
    catch { unsaved = true; }
  });

  let index = $state(-1);
  let board = $derived(boards[index]);
  let name = $state("");
  let sources = $state.raw(new Map<number,Source>());
  let loading = $state(true);
  let error = $state("");
  let status = $state("");
  let picked = $state<number[]>([]);
  let comparing = $state(false);
  let review = $state<""|"Present"|"Export">("");
  let presenting = $state(false);
  let paused = $state(false);
  let allowed = $state<number[]>([]);
  let saving = $state(false);
  let deleting = $state(false);
  let color = $state("#ff641a");
  let version = 0;
  let ordered = $derived(comparing
    ? picked.flatMap(id => board.tiles.filter(t => t.id === id))
    : [...(board?.tiles ?? [])].sort((a,b) => Number(b.pin)-Number(a.pin)));
  let entries = $derived(resolveTiles(ordered, sources));
  let approved = $derived(reviewed(entries,allowed));
  let visible = $derived(presenting ? approved.map(e => e.tile) : ordered);
  let free = $derived(board?.layout === "Freeform" && !comparing);
  let additions = $derived(ids.filter(id => !board?.tiles.some(t => t.id === id)));

  async function refresh() {
    const run = ++version;
    loading = true;
    review = "";
    presenting = false;
    allowed = [];
    error = status = "";
    const wanted = board ? board.tiles.map(t => t.id) : boards.flatMap(b => b.cover ? [b.cover] : []);
    const next = new Map<number,Source>();
    try {
      while (wanted.length) {
        const rows = await invoke<Source[]>("board_sources",{ids:wanted.splice(0,64)});
        if (run !== version) return;
        for (const row of rows) next.set(row.id,row);
      }
      sources = next;
      picked = picked.filter(id => next.has(id));
      if (picked.length < 2) comparing = false;
    } catch (e) {
      if (run !== version) return;
      sources = new Map();
      error = "Could not load board sources: " + String(e);
    } finally { if (run === version) loading = false; }
  }
  onMount(() => {
    refresh();
    const stop = listen("changed",() => {
      // Never drop from presentation into the unfiltered editor on a library event.
      if (presenting) paused = true;
      else refresh();
    });
    return () => { version++; stop.then(fn => fn()); };
  });
  function open(i:number) {
    index = i;
    comparing = deleting = false;
    picked = [];
    refresh();
  }
  function create() {
    const b = newBoard(name.trim() || "Untitled");
    try { addTiles(b,ids); }
    catch (e) { error = String(e); return; }
    boards.push(b);
    name = "";
    open(boards.length-1);
  }
  function add() {
    try { addTiles(board,additions); refresh(); }
    catch (e) { error = String(e); }
  }
  function start(tile: Tile, event: PointerEvent & {currentTarget:HTMLButtonElement}) {
    if (event.button !== 0 || tile.pin) return;
    const button = event.currentTarget;
    button.setPointerCapture(event.pointerId);
    const dx = event.clientX-tile.x, dy = event.clientY-tile.y;
    button.onpointermove = e => move(tile,e.clientX-dx,e.clientY-dy);
    button.onlostpointercapture = () => { button.onpointermove = null; };
  }
  function nudge(tile:Tile, e:KeyboardEvent) {
    const step = e.shiftKey ? 40 : 8;
    const delta:Record<string,number[]> = {ArrowLeft:[-step,0],ArrowRight:[step,0],ArrowDown:[0,step],ArrowUp:[0,-step]};
    if (!delta[e.key]) return;
    e.preventDefault();
    move(tile,tile.x+delta[e.key][0],tile.y+delta[e.key][1]);
    (e.currentTarget as HTMLElement).scrollIntoView({block:"nearest",inline:"nearest"});
  }
  async function share(action:"Export"|"Present") {
    await refresh();
    if (!loading && !error && entries.length) review = action;
  }
  async function confirm() {
    if (review === "Present") { presenting = true; review = ""; return; }
    saving = true;
    error = "";
    try {
      const run = version;
      status = await exportPNG(board,approved,() => run === version) ? "PNG saved" : "Export canceled";
      review = "";
    } catch (e) { error = String(e); }
    finally { saving = false; }
  }
</script>

{#if invalid}
  <p role="alert">Cannot read local boards. Saved data has not been changed.</p>
{:else}
  {#if unsaved}<p role="alert">Changes could not be saved. Check local storage before closing.</p>{/if}
  {#if error}<p role="alert">{error} <button class="ghost" onclick={refresh}>Reload sources</button></p>{/if}
  {#if status}<p role="status">{status}</p>{/if}
  {#if !board}
    <form class="bar" onsubmit={e => {e.preventDefault(); create();}}>
      <input aria-label="New board name" placeholder="Name a board" maxlength="60" bind:value={name}/>
      <button class="primary"><Plus/>Create{ids.length ? " with "+ids.length+" selected" : ""}</button>
    </form>
    <p>Choose Select in the library to bring links here. Open a board to add a selection. Boards are saved locally and excluded from bookmark backups.</p>
    <div class="gallery">
      {#each boards as b,i}
        {const cover = $derived(sources.get(b.cover ?? -1))}
        <button class="cover" onclick={() => open(i)}>
          {#if cover}<Picture item={cover}/>{:else}<span class="blank"> {b.tiles.length ? loading ? "Loading…" : "Cover unavailable" : "Empty board"}</span>{/if}
          <strong>{b.name || "Untitled"} · {b.tiles.length}</strong>
        </button>
      {/each}
    </div>
  {:else if paused}
    <p role="status">Presentation paused because the library changed. Stop sharing before returning to the editor.</p>
    <button class="ghost" onclick={() => {paused = false; refresh();}}>Exit presentation</button>
  {:else if review}
    <h3>Review before {review === "Present" ? "presenting" : "exporting"}</h3>
    <p>Check previews, titles, annotations and URLs for sensitive details. Private or sensitive addresses are excluded unless checked. Removed links are skipped.</p>
    {#each entries as {source,tile}}
      <div class="review">
        <Picture item={source}/>
        <div>
          {#if source.private}
            <label><input type="checkbox" disabled={saving} value={source.id} bind:group={allowed}/> Include sensitive address</label>
          {/if}
          <strong>{source.title || source.domain}</strong> · {source.url}
          <div>{tile.note}</div>
        </div>
      </div>
    {/each}
    <div class="bar">
      <button class="ghost" disabled={saving} onclick={() => review=""}>Cancel</button>
      <button class="primary" disabled={!approved.length || saving} onclick={confirm}>
        {saving ? "Saving…" : review} {approved.length} links
      </button>
      {#if review==="Export" && approved.length}
        {const size = $derived(sheet(approved.length))}
        PNG contact sheet · {size.width*size.scale} × {size.height*size.scale} px
      {/if}
    </div>
  {:else}
    {#if presenting}
      <div class="bar"><h2>{board.name || "Untitled"}</h2><button class="ghost" onclick={() => presenting=false}>Exit presentation</button></div>
    {:else}
      <div class="bar">
        <button class="ghost" onclick={() => open(-1)}><ArrowLeft/>All boards</button>
        <input aria-label="Rename board" maxlength="60" placeholder="Untitled" bind:value={board.name}/>
        {#if additions.length}<button class="primary" onclick={add}><Plus/>Add {additions.length} selected</button>{/if}
        {#if deleting}
          <button class="ghost" onclick={() => deleting=false}>Cancel</button>
          <button class="primary" onclick={() => {boards.splice(index,1); open(-1);}}>Delete board only</button>
        {:else}
          <button class="round" title="Delete board" onclick={() => deleting=true}><Trash2/></button>
        {/if}
      </div>
      <div class="bar">
        <select aria-label="Board layout" disabled={comparing} bind:value={board.layout}><option>Masonry</option><option>Freeform</option></select>
        <button class="ghost" disabled={picked.length<2} aria-pressed={comparing} onclick={() => comparing=!comparing}><Columns2/>{comparing ? "Back to board" : "Compare "+picked.length}</button>
        <button class="ghost" disabled={loading || !entries.length || saving} onclick={() => share("Present")}><Presentation/>Present</button>
        <button class="ghost" disabled={loading || !entries.length || saving} onclick={() => share("Export")}><Download/>Export PNG</button>
      </div>
    {/if}
    <div class="bar">
      {#if !presenting}
        <input type="color" aria-label="Palette color" bind:value={color}/>
        <button class="ghost" disabled={board.palette.length>=8 || board.palette.includes(color)} onclick={() => board.palette.push(color)}>Add color</button>
      {/if}
      {#each board.palette as c,i}
        <button class="chip" disabled={presenting} title={presenting ? c : "Remove "+c} onclick={() => board.palette.splice(i,1)}><span style:background={c}></span>{c}</button>
      {/each}
    </div>
    <!-- Keep the editor mounted during background refreshes so typing and drag capture survive. -->
    {#if loading && !sources.size}<p role="status">Loading sources…</p>
    {:else if !board.tiles.length}<p>Select links in the library, then choose Boards to add them here.</p>
    {:else}
      {#if !presenting && !comparing}
        <small>Check two links to compare. {free ? "Drag the move handle or focus it and use arrow keys (Shift for larger steps). Pin to lock." : "Pin links to put them first."}</small>
      {/if}
      <div class="viewport">
        <div class={{free,compare:comparing,masonry:!free && !comparing}}
          style:width={free ? maxX+tileWidth+"px" : undefined}
          style:height={free ? maxY+tileHeight+"px" : undefined}>
          {#each visible as tile (tile.id)}
            {const source = $derived(sources.get(tile.id))}
            <article style:left={tile.x+"px"} style:top={tile.y+"px"}>
              {#if !presenting && !comparing}
                <div class="tile-actions">
                  {#if free}
                    <button class="drag" title="Move with pointer or arrow keys" disabled={tile.pin} onpointerdown={e => start(tile,e)} onkeydown={e => nudge(tile,e)}><Move/></button>
                  {/if}
                  {#if source}
                    <input type="checkbox" aria-label={"Compare "+source.domain} value={tile.id} bind:group={picked} disabled={picked.length>=2 && !picked.includes(tile.id)}/>
                    <button title="Pin" aria-pressed={tile.pin} onclick={() => tile.pin=!tile.pin}><Pin/></button>
                    <button title="Use as cover" aria-pressed={board.cover===tile.id} onclick={() => board.cover=tile.id}><Image/></button>
                  {/if}
                  <button title="Remove from board" onclick={() => {removeTile(board,tile.id); picked=picked.filter(id=>id!==tile.id);}}><Trash2/></button>
                </div>
              {/if}
              {#if source}
                <Picture item={source}/>
                <strong>{source.title || source.domain}</strong>
                <div class="url" title={source.url}>{source.private ? "Sensitive · " : ""}{presenting || comparing ? source.url : source.domain}</div>
              {:else}
                <strong>Source unavailable</strong>
                <div>Removed links are not shared.</div>
              {/if}
              {#if presenting || comparing}
                <div class="note">{tile.note}</div>
              {:else}
                <textarea aria-label="Annotation" rows="2" placeholder="Add an annotation…" maxlength="200" bind:value={tile.note}></textarea>
              {/if}
            </article>
          {/each}
        </div>
      </div>
    {/if}
  {/if}
{/if}

<style>
  .bar,.tile-actions,.chip {display:flex;align-items:center;gap:8px;flex-wrap:wrap}
  .bar {margin-bottom:14px}
  .bar input:not([type=color]) {flex:1;min-width:150px;font-size:19px;font-weight:600;border-bottom:1px solid var(--edge);padding:8px}
  .chip span {width:25px;height:25px;border-radius:50%;border:1px solid var(--edge)}
  .chip:disabled {opacity:1;cursor:default}
  .gallery,.compare,.review {display:grid;gap:16px;grid-template-columns:repeat(auto-fill,minmax(230px,1fr))}
  .review {grid-template-columns:140px 1fr;align-items:center;border-top:1px solid var(--edge);padding:10px 0}
  .review label {display:flex;margin:0 0 6px;gap:6px;align-items:center}
  input[type=checkbox] {width:17px;height:17px;accent-color:var(--orange);padding:0;margin:0}
  .compare {grid-template-columns:repeat(2,minmax(0,1fr))}
  .cover,article {display:block;background:var(--panel);padding:12px;border-radius:18px;border:1px solid var(--edge);box-shadow:var(--shadow);text-align:left;overflow-wrap:anywhere}
  .blank {display:grid;place-items:center;aspect-ratio:1.92;background:var(--soft);border-radius:12px;margin-bottom:10px}
  .viewport {overflow:auto;max-height:62vh;padding:5px}
  .masonry {columns:260px;column-gap:16px}
  .masonry article {break-inside:avoid;margin-bottom:16px}
  .free {position:relative;background:radial-gradient(var(--edge) 1px, transparent 1px) 0 0 / 16px 16px}
  .free article {position:absolute;width:266px;max-height:356px;overflow:auto;background:var(--bg)}
  .free article:focus-within {z-index:1;outline:2px solid var(--orange)}
  .free strong {display:-webkit-box;-webkit-box-orient:vertical;-webkit-line-clamp:2;line-clamp:2;overflow:hidden}
  .tile-actions {margin-bottom:10px;justify-content:space-between}
  .tile-actions button {padding:5px;border-radius:8px}
  button[aria-pressed=true] {color:var(--orange);background:var(--soft)}
  .drag {touch-action:none;cursor:move}
  article :global(.picture),.cover :global(.picture),.review :global(.picture) {margin-bottom:9px;border-radius:10px}
  .compare :global(img) {object-fit:contain}
  .url {font-size:13px;color:var(--muted);margin:5px 0}
  .note {white-space:pre-wrap}
  textarea {padding:8px;resize:none;font-size:14px}
</style>
