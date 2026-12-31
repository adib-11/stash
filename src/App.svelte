<script lang="ts">
  import { preferences } from "./preferences";
  import { Channel, invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import { onMount, tick, untrack } from "svelte";
  import {
    Ellipsis,
    Lock,
    Library,
    LockKeyhole,
    Layers,
    Heart,
    Shuffle,
    Search,
    Plus,
    Menu,
    ArrowDown,
    ArrowUpRight,
    Inbox,
    Clock,
    BookOpen,
    Sun,
    Moon,
    Download,
    Upload,
    Puzzle,
    X,
    Sparkles,
    Bookmark,
    Trash2,
    Pencil,
    ArrowLeft,
    ArrowRight,
    Copy,
    Check,
    FolderOpen,
    Globe,
    Command,
    Image as PictureIcon,
    Activity,
  } from "@lucide/svelte";
  import Trash from "./Trash.svelte";
  import Boards from "./Boards.svelte";
  import Research from "./Research.svelte";
  import Windowed, { type View as Layout } from "./Windowed.svelte";
  import Sidebar from "./Sidebar.svelte";
  import ViewOptions from "./ViewOptions.svelte";
  import HoverPreview from "./HoverPreview.svelte";
  import Favicon from "./Favicon.svelte";
  import Quote from "./Quote.svelte";
  import { matchingHighlights, type Highlight } from "./highlights";
  import Reader from "./Reader.svelte";
  import AiPower from "./AiPower.svelte";
  import PreviewQueue from "./PreviewQueue.svelte";
  import SiteRules from "./SiteRules.svelte";
  import Picture from "./Picture.svelte";
  import Developer from "./Developer.svelte";
  import Visual from "./Visual.svelte";
  import Suggestions from "./Suggestions.svelte";
  import PrivateCollections from "./PrivateCollections.svelte";
  import EncryptedBackup from "./EncryptedBackup.svelte";
  import Snapshots from "./Snapshots.svelte";
  import AppUpdate, { type UpdateStatus } from "./AppUpdate.svelte";
  import CollectionCards from "./CollectionCards.svelte";
  import Collections, { collectionTarget, type Scope } from "./Collections.svelte";
  type Item = {
    hasDeveloper?:boolean;
    confirmTopic?: boolean;
    readerKey?: string;
    reading?: string;
    highlights?: Highlight[];
    id: number;
    url: string;
    domain: string;
    title: string;
    description: string;
    summary: string;
    kind: string;
    category: string;
    tags: string;
    notes: string;
    collection: string;
    favorite: boolean;
    date: number;
    stage: number;
    pictureRevision: number;
    facts?: string[];
    factsDate?: number;
    evidence?: string | null;
    revision: number;
    state: string;
  };
  function sourceDetails(item: Partial<Item>): string[] {
    if (!Array.isArray(item.facts)) return [];
    return item.facts.filter(f => typeof f === "string").slice(0,8).map(f => f.slice(0,160));
  }
  import { choices, dayMs, loadTimes, recent, weeklySeed, type Choice } from "./discovery";
  let pick = $state<Choice>("random");
  let project = $state("");
  let savedDay = $state(new Date().toLocaleDateString("sv-SE"));
  const storedLayout = preferences.getItem("view");
  const initialLayout = storedLayout === "grid" || storedLayout === "masonry" ? storedLayout : "list";
  const savedLaunchKey = preferences.getItem("launchKey");
  let track = $state(preferences.getItem("discoveryTrack") === "yes");
  let days = $state(Number(preferences.getItem("discoveryDays")) || 7);
  let visits = $state.raw(loadTimes(preferences, "discoveryVisits"));
  let rankOpened = $state(preferences.getItem("discoveryTrack") === "yes" && preferences.getItem("rankOpened") === "yes");
  let preferred:number[] = [];
  let dismissed = $state.raw(loadTimes(preferences, "discoveryHidden"));
  function record(key: string, values: Record<string,number>) {
    try { preferences.setItem(key, JSON.stringify(values)); }
    catch { say("Could not save Rediscover preferences."); }
    return values;
  }
  function resetVisits() {
    preferences.removeItem("discoveryVisits");
    visits = {};
    preferred = [];
    rankOpened = false;
    preferences.removeItem("rankOpened");
  }
  function discoveryRequest() {
    if (tab !== "Rediscover") return {group:scope ? "" : filter, ...scope, shuffle:null};
    const now = Date.now();
    const history = track ? visits : {};
    return {
      group: pick === "project" ? project : "",
      shuffle: pick === "weekly" ? weeklySeed(now) : Math.floor(seed * 2147483646) + 1,
      discovery: {
        mode:pick, day:savedDay, hidden:recent(dismissed,days,now),
        opened:Object.keys(history).map(Number), recent:recent(history,30,now),
      },
    };
  }
  const modKey = navigator.platform.includes("Mac") ? "⌘" : "Ctrl+";
  const tabs = [
    { label: "Library", icon: Library },
    { label: "Inbox", icon: Inbox, search: () => "no:collection" },
    { label: "Recent", icon: Clock,
      search: () => "after:" + new Date(Date.now() - 30 * dayMs).toISOString().slice(0,10) },
    { label: "Unread", icon: BookOpen, search: () => "is:unread" },
    { label: "Favorites", icon: Heart },
    { label: "Collections", icon: Layers },
    { label: "Rediscover", icon: Shuffle },
  ];
  const empty: Record<string, string> = {
    Library: "This library is empty.",
    Inbox: "Nothing left to file. Links without a collection appear here.",
    Recent: "Nothing saved in the last 30 days.",
    Unread: "Nothing left to read. Links stay here until you mark them as reading or read.",
    Favorites: "Use the heart on a resource to keep it here.",
    Collections: "This collection is empty.",
    Rediscover: "Nothing to suggest here yet. Try another suggestion above.",
  };
  const kinds = ["All", "Website", "Video", "Post", "Code"];

  type Cursor = [string, number];
  type Page = {
    ids: number[];
    changed: Item[];
    suggest: string | null;
    combined: boolean;
    loaded: number;
    selected: Item | null;
    total: number;
    size: number;
    retry: number;
    groups: [string, number][];
    cursor: Cursor | null;
  };
  let items = $state.raw<Item[]>([]),
    groups = $state.raw<[string, number][]>([]),
    total = $state(0),
    size = $state(0),
    incomplete = $state(0),
    pending = $state(false),
    cursor = $state<Cursor | null>(null),
    tab = $state("Library"),
    kind = $state("All"),
    query = $state(""),
    semantic = $state(false),
    suggestion = $state<string | null>(null),
    combined = $state(false),
    busy = $state(false),
    filter = $state(""),
    scope = $state.raw<Scope | null>(null),
    seed = $state(Math.random()),
    dark = $state(preferences.getItem("theme") === "dark"),
    layout = $state<Layout>(initialLayout),
    dense = $state(preferences.getItem("density") === "compact"),
    inspector = $state(preferences.getItem("inspector") === "yes"),
    hoverable = $state(preferences.getItem("hoverPreview") === "yes"),
    failed = $state(""),
    pagingError = $state(""),
    meaningPending = $state(false),
    mode = $state(""),
    message = $state(""),
    error = $state(""),
    current = $state<Partial<Item>>({}),
    loading = $state(true),
    working = $state(false);
  let dialog: HTMLDialogElement,
    searchBox: HTMLInputElement,
    timer: any,
    serial = 0;
  const narrowed = $derived(!!query.trim() || kind !== "All");
  let groupsView = $derived(tab === "Collections" && !filter && !query.trim());
  const resultStatus = $derived(busy || loading ? "" : groupsView ? `${groups.length} collections`
    : total ? `${items.length} of ${total} resources loaded` : "No resources found");
  type AI = {
    researchModel?: boolean;
    ready: boolean;
    running: boolean;
    done: number;
    total: number;
    error: string;
  };
  let ai = $state<AI | null>(null),
    aiHidden = $state(preferences.getItem("aiHidden") === "1"),
    aiTimer: any;
  let aiStatusError = $state("");
  let startingAI = $state(false);
  let aiSetupError = $state("");
  let aiRequest = 0;
  const gb = (n: number) => (n / 1e9).toFixed(2);
  async function checkAI() {
    clearTimeout(aiTimer);
    const request = ++aiRequest;
    const was = ai?.running;
    try {
      const status = await invoke<AI>("ai_status");
      if (request !== aiRequest) return;
      ai = status;
      aiStatusError = "";
      if (ai.running) aiTimer = setTimeout(checkAI, 1000);
      else if (was && ai.ready)
        say("On-device AI is ready. Summaries will appear as links are processed.");
      else if (was && ai.error) say(`AI setup stopped. ${ai.error}`);
    } catch (e) {
      if (request === aiRequest) aiStatusError = String(e);
    }
  }
  let offline = $state(false), switching = $state(false);
  const day = 24 * 60 * 60 * 1000;
  let automaticUpdates = $state(preferences.getItem("automaticUpdates") !== "off");
  let skippedUpdate = $state(preferences.getItem("skippedUpdate") ?? "");
  let reminderVersion = $state(preferences.getItem("updateReminderVersion") ?? "");
  let reminderAt = $state(Number(preferences.getItem("updateReminderAt")) || 0);
  let updateStatus = $state<UpdateStatus>({ status: "idle" });
  let updateOffered = $state(false);
  let dismissedPrompt = $state("");
  let restarting = $state(false);
  let updateTimer: ReturnType<typeof setTimeout> | undefined;
  let updateRetry = 30 * 60 * 1000;
  let updateClosed = false;
  let updateError = $state("");
  let installingUpdate = $state(false);
  let installedUpdate = $state("");
  let updateProgress = $state<{ received: number; total: number | null } | null>(null);
  function scheduleUpdate(delay: number) {
    clearTimeout(updateTimer);
    if (automaticUpdates && !updateClosed)
      updateTimer = setTimeout(checkUpdate, delay);
  }
  async function checkUpdate() {
    if (installedUpdate) return;
    if (installingUpdate) {
      scheduleUpdate(60_000);
      return;
    }
    if (updateStatus.status === "checking") return;
    updateStatus = { status: "checking" };
    updateError = "";
    let delay = day;
    try {
      if (offline || switching) updateStatus = { status: "offline" };
      else updateStatus = await invoke<UpdateStatus>("check_app_update");
      if (updateStatus.status === "available")
        updateOffered = updateStatus.version !== skippedUpdate &&
          (updateStatus.version !== reminderVersion || Date.now() >= reminderAt);
      else if (updateStatus.status === "current") updateOffered = false;
      if (updateStatus.status === "offline") delay = 15 * 60 * 1000;
      updateRetry = 30 * 60 * 1000;
    } catch {
      updateStatus = { status: "failed" };
      delay = updateRetry;
      updateRetry = Math.min(day, updateRetry * 2);
    } finally {
      scheduleUpdate(delay);
    }
  }
  function setAutomaticUpdates(enabled: boolean) {
    automaticUpdates = enabled;
    preferences.setItem("automaticUpdates", enabled ? "on" : "off");
    scheduleUpdate(0);
  }
  function deferUpdate(version: string, skip: boolean) {
    if (skip) {
      skippedUpdate = version;
      preferences.setItem("skippedUpdate", version);
    } else {
      if (skippedUpdate === version) {
        skippedUpdate = "";
        preferences.removeItem("skippedUpdate");
      }
      reminderVersion = version;
      reminderAt = Date.now() + day;
      preferences.setItem("updateReminderVersion", reminderVersion);
      preferences.setItem("updateReminderAt", String(reminderAt));
    }
    updateOffered = false;
    if (dialog.open) close();
  }
  async function restartUpdate() {
    if (!installedUpdate || restarting) return;
    restarting = true;
    try {
      await preferences.beforeLock?.();
      await invoke("restart_after_update");
    } catch (reason) {
      updateError = String(reason);
      restarting = false;
    }
  }
  async function openUpdate(version: string) {
    try { await invoke("open_app_release", { version }); }
    catch { updateError = "Could not open GitHub. Check network access and try again."; }
  }
  async function installUpdate(version: string) {
    if (installingUpdate || installedUpdate || offline || switching) return;
    dismissedPrompt = version;
    installingUpdate = true;
    updateError = "";
    updateProgress = null;
    const progress = new Channel<{ received: number; total: number | null }>();
    progress.onmessage = value => { updateProgress = value; };
    try {
      try { await preferences.beforeLock?.(); }
      catch (reason) { updateError = String(reason); return; }
      await invoke("install_app_update", { version, progress });
      installedUpdate = version;
    } catch {
      updateError = "Could not install the verified update. Try again or use the release on GitHub.";
    } finally {
      installingUpdate = false;
      updateProgress = null;
    }
  }
  function showUpdate(manual: boolean) {
    if (updateStatus.status === "available") dismissedPrompt = updateStatus.version;
    void show("Desktop updates");
    if (manual) void checkUpdate();
  }
  async function networkMode(value: boolean | null = null) {
    if (switching) return;
    switching = true;
    try {
      offline = await invoke<boolean>("network_mode", { offline: value });
      if (value !== null) {
        say(offline ? "Offline mode is on" : "Network access resumed");
        if (!offline) scheduleUpdate(0);
      }
    } catch (e) {
      if (dialog.open) error = String(e);
      else say(String(e));
    } finally { switching = false; }
  }
  async function setupAI() {
    if (startingAI) return;
    startingAI = true;
    aiSetupError = "";
    try {
      await invoke("ai_setup");
      await checkAI();
    } catch (e) {
      aiSetupError = String(e);
    } finally {
      startingAI = false;
    }
  }
  function say(m: string) {
    message = m;
    clearTimeout(timer);
    if (m) timer = setTimeout(() => (message = ""), 4600);
  }
  let transferProgress = $state<[number, number] | null>(null);
  let prompt = $derived(updateStatus.status === "available" && updateStatus.installable &&
    automaticUpdates && updateOffered && !offline && !switching && !mode && !working &&
    !transferProgress && !installingUpdate && !installedUpdate && dismissedPrompt !== updateStatus.version
    ? updateStatus.version : "");
  function acceptPrompt() {
    const version = prompt;
    if (!version) return;
    showUpdate(false);
    void installUpdate(version);
  }
  let refreshTimer: ReturnType<typeof setTimeout>;
  let dirty = false;
  function scheduleRefresh() {
    dirty = true;
    if (pending) return;
    clearTimeout(refreshTimer);
    refreshTimer = setTimeout(() => refresh(), 100);
  }
  let windowWidth = $state(innerWidth);
  let windowed = $state<ReturnType<typeof Windowed>>();
  let collections = $state<ReturnType<typeof Collections>>();
  let expandedProjects = $state.raw(new Set<string>());
  let hover = $state<ReturnType<typeof HoverPreview>>();
  // Below this width the dialog is more useful than a third column.
  const docked = $derived(inspector && windowWidth >= 1100);
  let inspected = $state.raw<Item | null>(null);
  let panel = $state<HTMLElement>();
  let followTimer: ReturnType<typeof setTimeout>;
  const viewed = () => dialog.open ? current : inspected ?? current;
  function inspect(x: Item) {
    clearTimeout(followTimer);
    if (!docked) return show("Resource", x);
    rememberQuery();
    inspected = x;
    copied = false;
  }
  // Wait for the arrow keys to settle, because details can start a release check when they open.
  function follow(x: Item) {
    clearTimeout(followTimer);
    if (docked && inspected && !selecting) followTimer = setTimeout(() => {
      if (docked && !selecting && !dialog.open && document.activeElement?.closest("[data-resource-id]")?.getAttribute("data-resource-id") === String(x.id))
        inspect(x);
    }, 200);
  }
  function leaveInspector() {
    (document.querySelector<HTMLElement>(`[data-resource-id="${inspected?.id}"] .card`) || heading || searchBox).focus();
  }
  function complain(m: string) {
    if (dialog.open) error = m;
    else say(m);
  }
  const blurb = (x: Item) => x.summary || x.description || x.notes || states[x.state] || x.url;
  // Count keyword rows separately. Similar cards can be ahead of their
  // natural keyword page, or absent from keyword results entirely.
  let loaded = 0;
  const visualQuery = $derived(/(?:^|\s)(color|similar):/.test(query));
  async function refresh(append = false, keywordsFirst = false) {
    const version = ++serial;
    pending = true;
    dirty = false;
    clearTimeout(refreshTimer);
    const previous = new Map(items.map((item) => [item.id, item]));
    const watched = mode === "Resource" ? current.id : inspected?.id;

    try {
      const result = await invoke<Page>("page", {
        request: {
          ...searchRequest(),
          semantic: semantic && !keywordsFirst,
          loaded: !items.length && restoring?.at ? null : loaded,
          cursor: append ? cursor : null,
          // Unknown entries ask for as many cards as the restored view had, in one request.
          known: append ? [] : !items.length && restoring?.at
            ? Array(Math.min(restoring.count, 2400)).fill([0,0]) : items.map((x) => [x.id, x.revision]),
          selected: watched ?? null,
        },
      });
      if (version !== serial) return;
      failed = "";
      if (append) pagingError = "";
      const next = append ? new Map(previous) : new Map<number, Item>();
      for (const x of result.changed) previous.set(x.id, x);
      for (const id of result.ids) {
        const row = previous.get(id);
        if (row) next.set(id, row);
      }
      const nextItems = [...next.values()];
      if (nextItems.length !== items.length || nextItems.some((item, i) => item !== items[i])) {
        const waiting = append ? [] : items.filter(x => x.state === "working");
        items = nextItems;
        if (waiting.length && waiting.every(x => next.has(x.id)) && !items.some(x => x.state === "working"))
          say("Finished processing links in this view");
      }
      loaded = (append ? loaded : 0) + (result.loaded ?? result.ids.length);
      cursor = result.cursor;
      total = result.total;
      suggestion = result.suggest;
      combined = result.combined;
      size = result.size;
      incomplete = result.retry;
      groups = result.groups;
      if (watched) {
        const selected = result.selected?.id === watched ? result.selected : next.get(watched);
        if (mode === "Resource" && current.id === watched) { if (selected) current = { ...selected }; }
        else if (inspected?.id === watched) inspected = selected ?? null;
      }
      if (keywordsFirst) {
        // Render local matches while waiting for the user to finish typing.
        // Reuse the keyed card list so a focused result survives reranking.
        busy = loading = false;
        await new Promise(resolve => setTimeout(resolve, 250));
        if (version === serial) await refresh();
        return;
      }
      if (restoring) {
        busy = loading = false;
        await tick();
        await new Promise(requestAnimationFrame);
        // The bundled font can shift the heading and every card below it.
        await document.fonts.ready;
        if (groupsView) {
          await collections?.ready();
          await tick();
        }
        if (version !== serial || !restoring) return;
        const { at, y, count, focusCollection } = restoring;
        // Stop near the old length if the card is gone, so a large library is never loaded whole.
        const missing = at ? !next.has(at.id) && items.length < count + 48
          : document.documentElement.scrollHeight < y + innerHeight;
        if (cursor && items.length < total && result.ids.length && missing && !groupsView) {
          await refresh(true);
          return;
        }
        if (!at || !windowed?.reveal(at)) window.scrollTo(0, y);
        // The in-view Back button is gone. Put focus on the collection it led from,
        // unless the user has already moved focus elsewhere while the view loaded.
        if (focusCollection !== undefined &&
            (document.activeElement === heading || document.activeElement === document.body)) {
          const target = document.querySelector<HTMLElement>(`[data-collection-target="${CSS.escape(focusCollection)}"]`);
          (target?.getClientRects().length ? target : heading)?.focus({preventScroll:true});
        }
        restoring = null;
      }
      savePlace();
      if (append && (!cursor || !result.ids.length) && items.length < total)
        scheduleRefresh();
    } catch (e) {
      if (version === serial) {
        // Keep the position for Try again.
        if (append && items.length) { restoring = null; pagingError = String(e); }
        else if (!items.length && (busy || loading || failed || meaningPending)) failed = String(e);
        else { restoring = null; say(String(e)); }
      }
    } finally {
      if (version === serial) {
        pending = busy = loading = meaningPending = false;
        if (dirty) scheduleRefresh();
      }
    }
  }
  $effect(() => {
    document.documentElement.classList.toggle("dark", dark);
    preferences.setItem("theme", dark ? "dark" : "light");
    preferences.setItem("view", layout);
    preferences.setItem("density", dense ? "compact" : "comfortable");
    preferences.setItem("inspector", inspector ? "yes" : "no");
    preferences.setItem("hoverPreview", hoverable ? "yes" : "no");
  });
  $effect(() => {
    const q = query.trim(), meaning = semantic;
    // Freeze the boost list across cursors so opening a card cannot change
    // the ordering halfway through a search.
    preferred = q && tab !== "Rediscover" && track && rankOpened
      ? untrack(() => recent(visits,30,Date.now()).sort((a,b)=>visits[b]-visits[a]).slice(0,256))
      : [];
    void tab;
    void filter;
    void scope;
    void kind;
    void seed;
    if (tab === "Rediscover") {
      void pick; void project; void savedDay; void dismissed; void days; void track; void visits;
    }
    void navigation;
    clearSelection();
    titleId = undefined;
    ++serial;
    clearTimeout(refreshTimer);
    pending = busy = true;
    meaningPending = !!q && meaning;
    items = [];
    total = 0;
    cursor = null;
    failed = "";
    pagingError = "";
    loaded = 0;
    const wait = setTimeout(() => refresh(false, !!q && meaning), q ? 90 : 0);
    return () => clearTimeout(wait);
  });
  let heading = $state<HTMLElement>();
  let last: HTMLElement | null = null;
  let place: string | null | undefined;
  // Removing or disabling the focused control drops focus. Return it once the control
  // is usable, or move to whatever took its place.
  function keepFocus() {
    if (!last || (working && !dialog.open)) return;
    const active = document.activeElement;
    if (active && active !== document.body && active !== last) return;
    if (last.isConnected) {
      if (active !== last && !last.matches(":disabled")) last.focus({preventScroll:true});
      return;
    }
    const next = dialog.open ? dialog.querySelector<HTMLElement>("button:enabled")
      : place && document.querySelector<HTMLElement>(`[aria-posinset="${place}"] .card`);
    (next || heading || searchBox).focus({preventScroll:true});
  }
  $effect(() => { if (!working) keepFocus(); });
  async function showMore(event: MouseEvent) {
    if (pending || !cursor) return;
    const button = event.currentTarget;
    const active = document.activeElement;
    const count = items.length;
    const request = refresh(true);
    const version = serial;
    await request;
    await tick();
    const focus = document.activeElement;
    const removed = button instanceof HTMLElement && button === active && !button.isConnected;
    const fallback = focus === heading || focus === document.body;
    if (version !== serial || (focus !== active && !(removed && fallback))) return;
    await windowed?.focusCard(count);
  }
  onMount(() => {
    const observer = new MutationObserver(keepFocus);
    observer.observe(document.body, {childList:true, subtree:true, attributeFilter:["disabled"]});
    void networkMode().then(() => scheduleUpdate(0));
    checkAI();
    const stop = listen("changed", scheduleRefresh);
    const stopUpdate = listen("check-app-update", () => {
      if (!working && !transferProgress) showUpdate(true);
    });
    const stopQuick = listen<string>("quick-search", ({payload}) => {
      // Ignore native events queued before a shortcut change or disable.
      if (launchKey && payload === launchKey && !dialog.open) launch();
    });
    if (savedLaunchKey) configure(savedLaunchKey);
    const stopProgress = listen<[number, number]>("transfer-progress", ({ payload }) => {
      if (transferProgress) transferProgress = payload;
    });
    return () => {
      ++serial;
      ++aiRequest;
      observer.disconnect();
      stop.then((fn) => fn());
      stopUpdate.then((fn) => fn());
      stopQuick.then((fn) => fn());
      stopProgress.then((fn) => fn());
      clearTimeout(refreshTimer);
      clearTimeout(aiTimer);
      clearTimeout(followTimer);
      clearTimeout(placeTimer);
      updateClosed = true;
      clearTimeout(updateTimer);
      clearTimeout(timer);
    };
  });
  const review = [
    ["is:blocked", "Blocked or restricted"],
    ["is:redirected", "Redirected during a successful page fetch"],
    ["is:gone", "Missing pages (404 or 410)"],
    ["is:limited", "Rate limited after retries"],
    ["is:stale", "Over 90 days old with no reading progress marked"],
    ["has:tracking", "Possible tracking parameters"],
    ["is:offline", "Repeated connection failures"],
    ["is:private", "Private addresses"],
    ["is:retrying", "Waiting for retry"],
    ["no:preview", "Missing previews"],
    ["no:collection", "No collection"],
    ["is:similar", "Repeated titles on the same site"],
  ] as const;
  type Health = Record<typeof review[number][0], number> & {
    previewBytes:number; reusableBytes:number; pairs:{ids:number[]; url:string}[];
  };
  type MergeRecord = Pick<Item,"id"|"url"|"title"|"collection"|"notes"|"highlights"|"tags"|"favorite">;
  type MergePlan = {keep:MergeRecord; other:MergeRecord; same:boolean; result:Partial<MergeRecord>};
  let report = $state.raw<Health | null>(null);
  let plan = $state.raw<MergePlan | null>(null);
  let discardCopy = $state(false);
  async function previewMerge(ids:number[]) {
    if (working || ids.length!==2) return;
    const source = mode;
    working = true;
    discardCopy = false;
    error = "";
    try {
      const result = await invoke<MergePlan>("merge_preview",{ids});
      if (dialog.open && source===mode) {
        plan=result;
        await show("Review merge");
      }
    } catch (e) { if (dialog.open && source===mode) error=String(e); }
    finally { working=false; }
  }
  function commitMerge() {
    if (plan) organize(discardCopy && plan.same ? "merge_trash" : "merge",
      JSON.stringify(plan),[plan.keep.id,plan.other.id]);
  }
  let scan = 0;
  async function reviewLibrary() {
    const version = ++scan;
    report = null;
    await show("Library health");
    try {
      const result = await invoke<Health>("library_health");
      if (version === scan && mode === "Library health") report = result;
    } catch (e) {
      if (version === scan && mode === "Library health") error = String(e);
    }
  }
  type SavedSearch = { query: string; semantic: boolean };
  function readSearches(key="savedSearches"): SavedSearch[] {
    try {
      const stored = JSON.parse(preferences.getItem(key) ?? "[]");
      return Array.isArray(stored) ? stored.filter(x => x && typeof x.query === "string" && typeof x.semantic === "boolean") : [];
    } catch { return []; }
  }
  let searches = $state.raw<SavedSearch[]>(readSearches());
  let keepQueries=$state(preferences.getItem("keepQueries")==="yes");
  let recentQueries=$state.raw<SavedSearch[]>(preferences.getItem("keepQueries")==="yes" ? readSearches("recentQueries") : []);
  function forgetRecent(){
    recentQueries=[];
    preferences.removeItem("recentQueries");
  }
  function rememberQuery(){
    const text=query.trim();
    if (!keepQueries || !text || text.length>256) return;
    recentQueries=[{query:text,semantic}, ...recentQueries.filter(x=>x.query!==text || x.semantic!==semantic)].slice(0,10);
    try { preferences.setItem("recentQueries", JSON.stringify(recentQueries)); }
    catch { say("Could not save recent searches."); }
  }
  function setSearches(rows: SavedSearch[]) {
    try {
      preferences.setItem("savedSearches", JSON.stringify(rows));
      searches = rows;
    } catch { say("Could not store saved searches."); }
  }
  function runSearch(saved: SavedSearch) {
    close();
    go("Library");
    semantic = saved.semantic;
    query = saved.query;
  }
  const isSaved = $derived(searches.some(x => x.query === query.trim() && x.semantic === semantic));
  type View = ReturnType<typeof snapshot> & {collectionTarget?: string};
  let back = $state.raw<View[]>([]), forward = $state.raw<View[]>([]);
  let restoring: (Pick<View, "y" | "at" | "count"> & {focusCollection?: string}) | null = null;
  let typing = false;
  function snapshot() {
    return { tab, filter, scope, query, kind, semantic, seed, pick, project, savedDay,
      y: window.scrollY, at: windowed?.place(), count: items.length };
  }
  let placeTimer: ReturnType<typeof setTimeout>;
  function savePlace() {
    clearTimeout(placeTimer);
    placeTimer = setTimeout(() => {
      // Searches are only kept when recent searches are on, so a search never replaces the stored place.
      if (query.trim() || pending || restoring || failed) return;
      const { query: _query, semantic: _semantic, ...place } = snapshot();
      try { preferences.setItem("place", JSON.stringify(place)); }
      catch { /* The library opens at the top next time. */ }
    }, 300);
  }
  function readPlace(): View | null {
    try {
      const x = JSON.parse(preferences.getItem("place") ?? "null");
      const text = [x.filter, x.project, x.savedDay].every(v => typeof v === "string");
      const numbers = [x.seed, x.y, x.count].every(v => Number.isFinite(v) && v >= 0);
      // A scroll position may be in the gap just above its anchor.
      const anchor = !x.at || (Number.isInteger(x.at.id) && x.at.id > 0 && Number.isFinite(x.at.offset));
      return text && numbers && anchor && tabs.some(t => t.label === x.tab) && kinds.includes(x.kind) && Object.hasOwn(choices, x.pick)
        ? { ...x, query:"", semantic:false } : null;
    } catch { return null; }
  }
  const stored = readPlace();
  if (stored) restore(stored);
  function remember(collectionTarget?: string) {
    back = [...back.slice(-49), {...snapshot(), collectionTarget}];
    forward = [];
    restoring = null;
    typing = false;
  }
  function restore(view: View, focusCollection?: string) {
    ({ tab, filter, scope, query, kind, semantic, seed, pick, project, savedDay } = view);
    restoring = { ...view, focusCollection };
  }
  function travel(next: boolean, focusCollection = false) {
    const stack = next ? forward : back;
    const view = stack.at(-1);
    if (!view || dialog.open) return;
    if (next) {
      back = [...back, snapshot()];
      forward = stack.slice(0,-1);
    } else {
      forward = [...forward, snapshot()];
      back = stack.slice(0,-1);
    }
    typing = false;
    restore(view, focusCollection ? view.collectionTarget ?? "" : undefined);
    // A repeated view can have the same filters but a different scroll position.
    navigation++;
  }
  let navigation = $state(0);
  function go(t: string, g = "", s: Scope | null = null, fromCollection?: string) {
    remember(fromCollection);
    tab = t;
    filter = g;
    scope = s;
    query = "";
    kind = "All";
    seed = Math.random();
    window.scrollTo(0, 0);
  }
  function enterCollection(name: string, target: Scope | null = null) {
    go("Collections", name, target, collectionTarget(name, target));
  }
  function allCollections() {
    const previous = back.at(-1);
    if (previous?.tab === "Collections" && !previous.filter && !previous.query.trim()) travel(false, true);
    else go("Collections");
  }
  const linkCount = $derived(
    current.url?.trim().split(/\s+/).filter(Boolean).length ?? 0,
  );
  // 1 = no browser previews, 2 = no automatic requests.
  let siteLimit = $state(0);
  $effect(() => {
    const urls = mode === "Save links" ? current.url?.trim() : "";
    siteLimit = 0;
    if (!urls) return;
    let stale = false;
    const wait = setTimeout(async () => {
      // The note is optional. Saving must work without it.
      const level = await invoke<number>("site_limit", { urls }).catch(() => 0);
      if (!stale) siteLimit = level;
    }, 200);
    return () => { stale = true; clearTimeout(wait); };
  });
  let opener: HTMLElement | null = null;
  let pinned = $state<number | null>(null);
  function restoreFocus() {
    if (dialog.open) return;
    const target = opener?.isConnected && opener !== document.body && !opener.matches(":disabled")
      ? opener : searchBox;
    target.focus({preventScroll:true});
    opener = null;
    pinned = null;
  }
  async function lockLibrary() {
    if (working || !preferences.beforeLock) return;
    working = true;
    try {
      await preferences.beforeLock();
      await invoke("lock_and_quit");
    } catch (reason) {
      error = String(reason);
      working = false;
    }
  }
  async function show(name: string, x: Partial<Item> = {}) {
    if (!dialog.open) {
      if (name==="Resource") rememberQuery();
      opener = document.activeElement instanceof HTMLElement ? document.activeElement : null;
      // Quick search can open from any control inside a virtualized card.
      pinned = x.id ?? (Number(opener?.closest<HTMLElement>("[data-resource-id]")?.dataset.resourceId) || null);
    }
    copied = false;
    quoteFilter = "";
    mode = name;
    dialog.setAttribute("aria-label", name);
    dialog.addEventListener("close", restoreFocus, { once: true });
    error = "";
    current = { ...x, highlights:x.highlights?.map(h => ({...h})) };
    if (name==="Edit resource") current.reading ??= "unread";
    await tick();
    if (mode !== name) return;
    dialog.scrollTop = 0;
    if (!dialog.open) dialog.showModal();
    else dialog.querySelector("button")?.focus({preventScroll:true});
    dialog.querySelector<HTMLInputElement | HTMLTextAreaElement>(
      "input:not([type]), input[type='text'], input[type='search'], input[type='url'], input[type='password'], textarea",
    )?.focus();
  }
  function close() {
    dialog.close();
    mode = "";
    error = "";
  }
  async function archivePdf(item: Partial<Item>) {
    if (working || !item.id) return;
    working = true;
    error = "";
    try {
      if (await invoke<boolean>("attach_pdf", {id:item.id})) {
        await show("Offline reader", item);
        await refresh();
      }
    } catch(e) { error = String(e); }
    finally { working = false; }
  }
  function visit(item: Partial<Item>) {
    if (offline && item.readerKey) return show("Offline reader", item);
    return act("visit", { url: item.url, id: item.id, state: item.state });
  }
  async function act(cmd: string, args: Record<string, unknown> = {}) {
    if (working) return;
    working = true;
    error = "";
    try {
      if (cmd === "transfer") transferProgress = [0, 0];
      const res = await invoke<any>(cmd, args);
      if (cmd === "visit" && track && typeof args.id === "number" && args.state !== "private") {
        visits = record("discoveryVisits", {...visits,[args.id]:Date.now()});
      }
      if (cmd === "transfer" && !args.export && res) go("Library");
      if (cmd === "add") {
        const report = `${res.saved} saved · ${res.duplicates} duplicates`;
        if (res.saved && (tab !== "Library" || narrowed)) go("Library");
        if (res.rejected.length) {
          current.url = res.rejected.join("\n");
          error = report + ". Fix the remaining invalid links below.";
          if (res.saved) await refresh();
          return;
        }
        say(report);
      }
      if (cmd === "edit") say("Changes saved");
      if (cmd === "retry") say(res ? `Queued ${res} for retry` : "No eligible links to retry");
      if (cmd === "retry_all") say("Trying again…");
      if (cmd === "transfer" || cmd === "connect") say(res);
      if (cmd !== "visit" && cmd !== "connect") {
        close();
        await refresh();
      }
    } catch (e) {
      if (dialog.open) error = String(e);
      else say(String(e));
    } finally {
      transferProgress = null;
      working = false;
    }
  }
  let saving = $state<Record<number, true>>({});
  async function favorite(x: Item) {
    if (saving[x.id]) return;
    const value = !x.favorite;
    saving[x.id] = true;
    try {
      await invoke("edit", { id: x.id, input: { favorite: value } });
      items = items.map(row => row.id === x.id ? {...row, favorite: value} : row);
    } catch (e) {
      say(`Could not update favorite. ${e}`);
      return;
    } finally {
      delete saving[x.id];
    }
    if (!busy) await refresh();
    else scheduleRefresh();
  }
  let quoteFilter = $state("");
  let copied = $state(false);
  async function copyQuote({quote, captured, source = viewed().url}: Highlight) {
    const card = viewed().url;
    const attribution = [source === card ? viewed().title || viewed().domain : "Original source", source, "Saved " + date(captured)].join(" · ");
    try {
      await navigator.clipboard.writeText(quote.split(/\r?\n/).map(line => "> " + line).join("\n") + "\n\n" + attribution);
      if (card===viewed().url) say("Quote and source copied");
    } catch {
      complain("Could not copy. Select the quote and source manually.");
    }
  }
  async function copyLink(markdown = false, hit?: Item) {
    const item = hit ?? viewed();
    const url = item.url;
    if (!url) return;
    try {
      const title = (item.title || url).replace(/[\\[\]]/g, "\\$&").replace(/[\r\n]+/g," ");
      await navigator.clipboard.writeText(markdown ? `[${title}](<${url}>)` : url);
      if (hit) {
        say(markdown ? "Markdown copied" : "Link copied");
        if (mode === "Quick search" && hits[activeHit] === hit) close();
      } else if (viewed().url === url) copied = true;
    } catch {
      if (hit && mode === "Quick search") error = "Copy failed. Press Enter to inspect the URL.";
      else if (viewed().url === url) complain("Copy failed. Select the URL above and copy it manually.");
    }
  }
  let selecting = $state(false), chosen = $state.raw(new Set<number>());
  let anchor: number | undefined;
  let bulkText = $state(""), canUndo = $state(false);
  let undoNotice = $state(""), undoRevision = $state(0);
  async function dismissUndoNotice() {
    undoNotice = "";
    await tick();
    keepFocus();
  }
  function searchRequest() {
    const search = tabs.find(t => t.label === tab)?.search?.() ?? "";
    return {query:[search,query.trim()].filter(Boolean).join(" "),preferred,semantic,kind,
      favorites:tab==="Favorites",...discoveryRequest(),known:[]};
  }
  type Match = { request:ReturnType<typeof searchRequest>; mark:string; count:number };
  let matching = $state.raw<Match | null>(null);
  let selectionVersion = 0;
  const selectedCount = $derived(matching ? Math.max(0,matching.count-chosen.size) : chosen.size);
  const selectedCard = (id:number) => matching ? !chosen.has(id) : chosen.has(id);
  async function selectAll() {
    const version = ++selectionVersion;
    const request = searchRequest();
    try {
      const result = await invoke<{count:number;mark:string}>("select_matching",{request});
      if (version!==selectionVersion) return;
      if (result.count!==total) {
        say("Results changed. Review the refreshed list and try again.");
        await refresh();
        return;
      }
      matching = {request,...result};
      anchor = undefined;
      chosen = new Set();
    } catch(e) { say(String(e)); }
  }
  function clearSelection() {
    ++selectionVersion;
    matching = null;
    selecting = false;
    anchor = undefined;
    chosen = new Set();
  }
  function toggle(id: number, range: boolean) {
    ++selectionVersion;
    const next = new Set(chosen);
    const start = items.findIndex(x => x.id === anchor);
    const end = items.findIndex(x => x.id === id);
    if (range && start >= 0) {
      for (const x of items.slice(Math.min(start,end), Math.max(start,end)+1)) {
        if (matching) next.delete(x.id); else next.add(x.id);
      }
    } else if (!next.delete(id)) next.add(id);
    chosen = next;
    anchor = id;
  }
  async function organize(action: string, value = "", explicit?:number[]) {
    const all = !explicit && action !== "undo" ? matching : null;
    const ids = explicit ?? [...chosen];
    const count = all ? selectedCount : ids.length;
    if (working) return;
    working = true;
    error = "";
    try {
      if (all) await invoke("organize_matching",{selection:{request:all.request,mark:all.mark,without:ids},action,value});
      else await invoke("organize", {ids, action, value});
      canUndo = action !== "restore" && action !== "undo";
      clearSelection();
      const target = opener;
      if (dialog.open) close();
      const notice = action === "undo" ? "Change undone" : action === "restore" ? "Resource restored" :
        action === "merge" ? "Notes merged · both links kept" : action === "merge_trash" ? "Notes merged · duplicate moved to Trash" :
        action === "trash" ? `${count} moved to Trash` : `${count} updated`;
      undoNotice = canUndo ? notice : "";
      ++undoRevision;
      say(canUndo ? "" : notice);
      await refresh();
      await tick();
      // A refresh can remove the restored card after the close event has fired.
      if (target && !target.isConnected && document.activeElement === document.body && !dialog.open)
        searchBox.focus({preventScroll:true});
    } catch (e) {
      if (dialog.open) error = String(e);
      else say(String(e));
    } finally { working = false; }
  }
  let launchKey = $state(""), registering = $state(false);
  let phrase = $state(""), hits = $state.raw<Item[]>([]), activeHit = $state(0);
  let searching = $state(false);
  const hit = $derived(hits[activeHit]);
  const filing = $derived(mode === "Choose collection");
  async function configure(key: string) {
    if (registering) return;
    registering = true;
    try {
      await invoke("launcher_key", { key });
      launchKey = key;
      preferences.setItem("launchKey", key);
      error = "";
    } catch (e) {
      if (dialog.open) error = String(e);
      else say(String(e));
    } finally { registering = false; }
  }
  let launchSession = 0;
  function launch() {
    ++launchSession;
    phrase = "";
    hits = [];
    show("Quick search");
  }
  $effect(() => {
    if (mode !== "Quick search") return;
    const q = phrase.trim();
    let live = true;
    searching = true;
    error = "";
    hits = [];
    activeHit = 0;
    const wait = setTimeout(async () => {
      try {
        const rows = await invoke<Item[]>("quick_search", {query:q});
        if (live) hits = rows;
      } catch (e) {
        if (live) error = String(e);
      } finally { if (live) searching = false; }
    }, 70);
    return () => { live = false; clearTimeout(wait); };
  });
  function quickKeys(e: KeyboardEvent) {
    if (e.isComposing || !hits.length) return;
    if (e.key === "ArrowUp" || e.key === "ArrowDown") {
      e.preventDefault();
      activeHit = (activeHit + (e.key === "ArrowDown" ? 1 : -1) + hits.length) % hits.length;
      document.getElementById("quick-" + activeHit)?.scrollIntoView({block:"nearest"});
    } else if (e.key === "Enter") {
      e.preventDefault();
      const item = hits[activeHit];
      if (e.metaKey || e.ctrlKey) visit(item);
      else show("Resource", item);
    }
  }
  async function pasteLinks() {
    const session = launchSession;
    try {
      const url = await navigator.clipboard.readText();
      if (mode === "Quick search" && session === launchSession) show("Save links", {url});
    } catch {
      if (mode === "Quick search" && session === launchSession) {
        await show("Save links");
        error = "Clipboard unavailable. Paste your links into the box.";
      }
    }
  }
  let titleId = $state<number>(), titleDraft = $state("");
  let titleInput = $state<HTMLInputElement>();
  async function rename(id:number, title:string) {
    if (dialog.open) close();
    titleId = id;
    titleDraft = title;
    await tick();
    titleInput?.select();
  }
  function endRename() {
    const id = titleId;
    titleId = undefined;
    document.querySelector<HTMLElement>(`[data-resource-id="${id}"] .card`)?.focus();
  }
  async function saveTitle(id:number) {
    const title = titleDraft.trim();
    if (working || !title) return;
    working = true;
    try {
      await invoke("edit",{id,input:{title}});
      endRename();
      say("Title saved");
      await refresh();
    } catch(e) { say(String(e)); }
    finally { working = false; }
  }
  function cardKey(e:KeyboardEvent, x:Item) {
    if (selecting || working || e.altKey || e.ctrlKey || e.metaKey || e.isComposing) return;
    const menu = e.key==="ContextMenu" || (e.shiftKey && e.key==="F10");
    const move = e.key.toLowerCase()==="m";
    if (!menu && !move && e.key!=="F2" && e.key!=="Delete") return;
    e.preventDefault();
    if (e.repeat) return;
    if (menu) show("Link actions", x);
    else if (e.key==="F2") rename(x.id,x.title);
    else if (move) {bulkText="";show("Choose collection",x);}
    else show("Move to Trash?",x);
  }
  // Use pointer events so native webview file-drop handling cannot consume the drag.
  let gesture: {startX:number;startY:number;pointer:number;id:number} | null = null;
  let draggedId = $state<number | null>(null), dropTarget = $state("");
  const dragging = $derived(draggedId !== null);
  let skipClick = false;
  function startDrag(e:PointerEvent, id:number) {
    skipClick = false;
    if (e.button || e.pointerType!=="mouse" || selecting || working || !groups.length) return;
    gesture = {startX:e.clientX,startY:e.clientY,pointer:e.pointerId,id};
  }
  function destination(e:PointerEvent) {
    return document.elementFromPoint(e.clientX,e.clientY)?.closest<HTMLElement>("[data-drop]")?.dataset.drop ?? "";
  }
  function moveDrag(e:PointerEvent) {
    if (!gesture || e.pointerId!==gesture.pointer) return;
    if (!(e.buttons & 1)) return stopDrag();
    if (!dragging && Math.hypot(e.clientX-gesture.startX,e.clientY-gesture.startY)<7) return;
    draggedId = gesture.id;
    skipClick = true;
    dropTarget = destination(e);
  }
  function stopDrag(e?:PointerEvent) {
    if (e && gesture && e.pointerId!==gesture.pointer) return;
    const folder = e && dragging && destination(e);
    if (folder && gesture && !dialog.open) organize("collection",folder,[gesture.id]);
    gesture = null;
    draggedId = null;
    dropTarget = "";
    setTimeout(()=>skipClick=false,0);
  }
  function keys(e: KeyboardEvent) {
    if (e.key==="Escape" && gesture) return stopDrag();
    if (e.key==="Escape" && titleId && !dialog.open && !working) return endRename();
    if (e.key === "Escape" && selecting && !dialog.open) clearSelection();
    if (e.isComposing || e.defaultPrevented) return;
    if (docked && !dialog.open && e.target instanceof HTMLElement) {
      if (e.key === "Escape" && panel?.contains(e.target)) return leaveInspector();
      if (e.key === "Enter" && !selecting && !e.metaKey && !e.ctrlKey && !e.altKey && e.target.matches(".card")) {
        e.preventDefault();
        if (e.repeat) return;
        e.target.click();
        tick().then(() => panel?.focus());
        return;
      }
    }
    if (e.key === " " && !e.altKey && !e.metaKey && !e.ctrlKey && !e.shiftKey) {
      if (mode === "Resource" && document.activeElement === dialog.querySelector("button")) {
        e.preventDefault();
        if (!e.repeat) close();
        return;
      }
      if (!dialog.open && e.target instanceof HTMLElement && e.target.matches(".card")) {
        e.preventDefault();
        if (!e.repeat) e.target.click();
        return;
      }
    }
    if (!dialog.open && !(e.target instanceof HTMLInputElement) &&
        ((e.altKey && ["ArrowLeft","ArrowRight"].includes(e.key)) ||
         (e.metaKey && ["[","]"].includes(e.key)))) {
      e.preventDefault();
      travel(e.key === "ArrowRight" || e.key === "]");
      return;
    }
    if ((e.metaKey || e.ctrlKey) && (!dialog.open || mode === "Quick search")) {
      if (e.key.toLowerCase() === "p" && e.shiftKey && !dialog.open) {
        e.preventDefault();
        launch();
      }
      if (e.key === "k") {
        e.preventDefault();
        if (dialog.open) {
          // Restore to the search field even when the native close event arrives later.
          opener = searchBox;
          close();
        }
        searchBox.focus();
      }
      if (e.key === "n") {
        e.preventDefault();
        show("Save links");
      }
    }
  }
  const states: Record<string, string> = {
    working: "Getting the preview and summary…",
    retry: "This site did not respond. Stash will try again by itself.",
    offline: "This site did not respond after several tries.",
    limited: "This site limited requests. Wait before trying again.",
    gone: "The server reported this page missing (404 or 410).",
    blocked:
      "This page needs a sign-in, refuses apps like Stash or no longer exists. If you can open it in your browser, use Save to Stash there.",
    rule: "Your website rules limit what Stash loads for this link. Change them in Settings under Network access.",
    private: "This is a private address, so Stash does not open it.",
    text: "This page has no readable text to summarize.",
    image: "No preview image is available for this page.",
  };
  const canRetry = (x: Partial<Item>) =>
    !!x.state && !["working", "private", "rule"].includes(x.state);
  const date = (n: number) =>
    new Date(n * 1000).toLocaleDateString("en-US", {
      month: "short",
      day: "numeric",
      year: "numeric",
    });
</script>

<svelte:window onpointermove={moveDrag} onpointerup={(e)=>{if(gesture) stopDrag(e);}} onpointercancel={()=>stopDrag()} onblur={()=>stopDrag()} onkeydown={keys} onscroll={savePlace} bind:innerWidth={windowWidth} />
<svelte:document onpointerdown={() => (last = null)} onfocusin={(e) => {
  last = e.target as HTMLElement;
  place = last.closest("[aria-posinset]")?.getAttribute("aria-posinset");
}} />
<span class="sr-only" role="status">{resultStatus}</span>
<header>
  <button class="brand" onclick={() => go("Library")}><i></i>Stash</button>
  <div class="history">
    <button title="Back" aria-disabled={!back.length} onclick={() => travel(false)}><ArrowLeft /></button>
    <button title="Forward" aria-disabled={!forward.length} onclick={() => travel(true)}><ArrowRight /></button>
  </div>
  <div class="search">
    <Search /><input
      aria-label="Search library"
      bind:this={searchBox}
      placeholder={semantic ? "Describe a resource…" : "Search your library…"}
      oninput={(event) => { if (!typing) remember(); typing = true; query = event.currentTarget.value; }}
      onblur={() => (typing = false)}
      value={query}
    />{#if query}<button title="Clear search" onclick={() => { remember(); query = ""; searchBox.focus(); }}>
        <X />
      </button>{/if}<button
      class={semantic ? "on" : ""}
      aria-pressed={semantic}
      title={semantic ? "Return to keyword search" : "Search by meaning"}
      onclick={() =>
        ai && !ai.ready && !semantic
          ? show("On-device AI")
          : (remember(), semantic = !semantic)}
    >
      <Sparkles />
    </button>
  </div>
  <button
    class="round accent"
    title="Save link ({modKey}N)"
    onclick={() => show("Save links")}
  >
    <Plus />
  </button>
  <button
    class="round"
    title="Library settings"
    onclick={() => show("Settings")}
  >
    <Menu />
  </button>
  {#if updateOffered}
    <button class="round" aria-label="Desktop update available" title="Desktop update available"
      onclick={() => showUpdate(updateStatus.status !== "available")}><Download /></button>
  {/if}
</header>
{#snippet resource(current: Partial<Item>)}
    <Picture item={current as Item} />
    {#if current.state!=="private"}
      <button class="ghost" onclick={()=>show("Visual search",current)}><PictureIcon />Find similar previews</button>
      {#if current.id && current.pictureRevision}
        <button class="ghost" onclick={()=>runSearch({query:`similar:${current.id}`,semantic:false})}>Filter by similar layout</button>
      {/if}
    {/if}
    <h2>{current.title || current.domain}</h2>
    {#if current.readerKey && !offline}<button class="primary" onclick={()=>show("Offline reader",current)}>Read offline</button>{/if}
    <details>
      <summary>Archive a local PDF</summary>
      <p>Choose a PDF for this link. Stash keeps a local copy in the offline reader and includes it in backups. Files for this link can total up to 6 MB.</p>
      <button class="ghost" disabled={working} onclick={()=>archivePdf(current)}>Choose PDF…</button>
    </details>
    <small>{current.url}</small>
    {#if sourceDetails(current).length}
      <section class="source-facts" aria-label="Source details">
        <small>Source details{current.factsDate ? " · captured " + date(current.factsDate) : ""}</small>
        <ul>{#each sourceDetails(current) as detail}<li>{detail}</li>{/each}</ul>
      </section>
    {/if}
    {#if current.summary}<p><Sparkles /> {current.summary}</p>{/if}
    {#if current.description !== current.summary}<p>
        {current.description || ""}
      </p>{/if}
    <p>{current.notes || ""}</p>
    {#if current.id}
      {#key current.id}
        <Developer id={current.id} saved={!!current.hasDeveloper} offline={offline || switching} changed={scheduleRefresh}/>
      {/key}
    {/if}
    {#if current.reading}<small>Reading status · {current.reading}</small>{/if}
    {#if current.highlights?.length}
      <h3>Highlights</h3>
      <label>Search highlights and annotations<input type="search" bind:value={quoteFilter} /></label>
      {#each matchingHighlights(current.highlights,quoteFilter) as highlight}
        <Quote {highlight} />
        <small>Saved {date(highlight.captured)}</small>
        <button class="ghost" onclick={() => copyQuote(highlight)}>Copy with source</button>
        {#if highlight.annotation}<p>{highlight.annotation}</p>{/if}
      {:else}<p role="status">No matching highlights.</p>{/each}
    {/if}
    {#if current.state}<p role="status">{states[current.state]}</p>{/if}
    {#if canRetry(current)}
      <button
        class="ghost"
        disabled={working}
        onclick={() => act("retry", { ids: [current.id] })}
      >
        {current.state === "retry" ? "Retry now" : "Retry"}
      </button>
    {/if}
    <div class="actions">
      {#each (current.tags || "")
        .split(",")
        .map((t) => t.trim())
        .filter(Boolean) as tag}<button
          class="ghost"
          onclick={() => {
            close();
            go("Library");
            semantic = false;
            query = tag;
          }}
        >
          {tag}
        </button>{/each}
    </div>
    <div class="actions">
      <button
        class="primary"
        onclick={() => visit(current)}
      >
        {offline && current.readerKey ? "Open saved copy" : "Open original"}<ArrowUpRight />
      </button><button
        class="round"
        title={copied ? "Copied" : "Copy link"}
        onclick={() => copyLink()}
      >
        {#if copied}<Check />{:else}<Copy />{/if}
      </button><span class="sr-only" role="status">{copied ? "Link copied" : ""}</span><button
        class="round"
        title="Edit"
        onclick={() => show("Edit resource", current)}
      >
        <Pencil />
      </button><button
        class="round"
        title="Move to Trash"
        onclick={() => show("Move to Trash?", current)}
      >
        <Trash2 />
      </button>
    </div>
    <div class="actions">
      <button class="ghost" onclick={() => copyLink(true)}>Copy Markdown</button>
      <button class="ghost" onclick={() => organize("favorite", String(!current.favorite), [current.id!])}>
        <Heart />{current.favorite ? "Unfavorite" : "Favorite"}
      </button>
    </div>
{/snippet}
{#snippet progress(a: AI)}
  <div class="ai-progress">
    <progress aria-label="AI download" max={a.total} value={a.total ? a.done : undefined}></progress>
    <small>
      {!a.total ? "Preparing download…" : a.done >= a.total
        ? "Checking the models…"
        : `${gb(a.done)} of ${gb(a.total)} GB`}
    </small>
  </div>
{/snippet}
<div class="shell">
<Sidebar {tabs} {tab} {go} />
<main>
  {#if offline || switching}
    <section class="setup" role="status">
      <strong>{switching ? "Checking network mode…" : "Offline mode"}</strong>
      <span>{switching ? "Waiting for network activity to settle…" : "Previews and model downloads are paused."}</span>
      <button class="ghost" disabled={switching} onclick={() => show("Network access")}>Manage</button>
    </section>
  {:else if ai?.running || (!aiHidden && (aiStatusError || (ai && !ai.ready)))}
    <section class="setup" aria-label="On-device AI setup">
      <Sparkles />
      <div>
        <strong>
          {aiStatusError ? "Could not check AI status" : ai?.running ? "Setting up on-device AI" : "Turn on AI summaries"}
        </strong>
        {#if ai?.running && !aiStatusError}{@render progress(ai)}{:else}<span>
            {aiStatusError || aiSetupError || ai?.error ||
              "Automatic summaries, topics and search by meaning. Free, and everything runs on this computer."}
          </span>{/if}
      </div>
      {#if aiStatusError}
        <button class="ghost" onclick={checkAI}>Retry AI status</button>
      {:else if ai && !ai.running}
        <button class="primary" disabled={startingAI} onclick={setupAI}>
          {startingAI ? "Starting…" : ai.done ? "Resume" : `Set up · ${gb(ai.total)} GB`}
        </button>
      {/if}
      {#if !ai?.running}
        <button
          class="round"
          title="Hide. You can set up AI later in Settings."
          onclick={() => {
            aiHidden = true;
            preferences.setItem("aiHidden", "1");
          }}
        >
          <X />
        </button>
      {/if}
    </section>
  {/if}
  {#if !busy && !loading && !failed && !size && tab === "Library" && !narrowed}
    <div class="welcome">
      <section class="intro">
        <div class="eyebrow"><b></b>Personal library</div>
        <h1 bind:this={heading} tabindex="-1">Keep the good<br />parts of the web.</h1>
        <p>
          Save a link to get a visual preview, a short description and
          searchable topics on this device.
        </p>
        <div class="actions">
          <button class="primary" onclick={() => show("Save links")}>
            <Plus />Save a link
          </button><button
            class="ghost"
            onclick={() => show("Import bookmarks")}
          >
            <Download />Import bookmarks
          </button>
          <button class="ghost" disabled={!!matching} onclick={() => show("Boards")}>Boards</button>
        </div>
      </section>
      <section class="art" aria-label="Illustration of stacked bookmarks">
        <div class="sheet back"></div>
        <div class="sheet mid"></div>
        <div class="sheet top"><Bookmark fill="white" /></div>
        <div class="caption"><span>Stash</span><span>Local library</span></div>
      </section>
      {#each [{ icon: Puzzle, title: "Save from your browser", text: "Capture a preview of the tab you’re reading.", action: "Browser extension" }, { icon: Sparkles, title: "Find it by memory", text: "Describe what you remember with local search.", action: "Search tips" }, { icon: FolderOpen, title: "Bring your bookmarks", text: "Import an HTML file or restore a Stash backup.", action: "Import bookmarks" }] as f}
        <button class="feature" onclick={() => show(f.action)}>
          <span class="line">
            <f.icon /><span class="round"><ArrowUpRight /></span>
          </span><strong>{f.title}</strong><span>{f.text}</span>
        </button>
      {/each}
    </div>
  {:else}
    <div class="toolbar">
      <div class="title">
        {#if filter}<button
            class="round"
            title="All collections"
            onclick={allCollections}
          >
            <ArrowLeft />
          </button>{/if}
        <h1 bind:this={heading} tabindex="-1">{filter || tab}</h1>
        <small>{busy || loading ? "" : groupsView ? groups.length : total}</small>
        <button class="ghost" disabled={!!matching} onclick={() => show("Boards")}>Boards</button>
      </div>
      {#if !groupsView && items.length}
        <button class="ghost" onclick={() => selecting ? clearSelection() : selecting = true}>{selecting ? "Done" : "Select"}</button>
      {/if}
      {#if !groupsView && incomplete > 1}<button
          class="ghost"
          title="Try again to get missing previews and summaries"
          disabled={working}
          onclick={() => act("retry_all")}
        >
          Retry all ({incomplete})
        </button>{/if}
      {#if !groupsView}<div class="filters">
          {#each kinds as k}<button
              aria-pressed={kind === k}
              class={kind === k ? "chosen" : ""}
              onclick={() => {
                if (kind !== k) remember();
                kind = k;
              }}
            >
              {k === "All" ? "All" : k + "s"}
            </button>{/each}
        </div>
<ViewOptions bind:view={layout} bind:dense bind:inspector bind:hover={hoverable} wide={windowWidth >= 1100} />{/if}
    </div>
    {#if tab === "Rediscover"}
      <section class="discover" aria-label="Rediscover settings">
        <select aria-label="Suggestions" bind:value={pick}>
          {#each Object.entries(choices) as [key, choice]}
            <option value={key} disabled={key==="project" && !groups.length}>{choice[0]}</option>
          {/each}
        </select>
        {#if pick === "project"}
          <select aria-label="Project" bind:value={project}>
            <option value="">All projects</option>
            {#each groups as [name]}<option value={name}>{name}</option>{/each}
          </select>
        {:else if pick === "together"}
          <input type="date" aria-label="Saved on" bind:value={savedDay}/>
        {:else if pick === "random"}
          <button class="ghost" onclick={() => seed = Math.random()}>Shuffle</button>
        {/if}
        <span>{choices[pick][1]}</span>
        <details>
          <summary>Preferences</summary>
          <label>Hide dismissed cards for
            <select bind:value={days} onchange={(e) => preferences.setItem("discoveryDays", e.currentTarget.value)}>
              {#each [1,7,30] as n}<option value={n}>{n} {n===1?"day":"days"}</option>{/each}
            </select>
          </label>
          <button class="ghost" onclick={() => dismissed = record("discoveryHidden",{})}>Show dismissed</button>
          <label><input type="checkbox" checked={track} onchange={() => {
            track = !track;
            preferences.setItem("discoveryTrack", track ? "yes" : "no");
            if (!track) resetVisits();
          }}/>Remember opens locally</label>
          <button class="ghost" onclick={resetVisits}>Clear history</button>
          <p>Stores the resource ID and last open time locally. Turning this off clears history.</p>
        </details>
        {#if !track && ["forgotten","topics","unread"].includes(pick)}
          <strong>History is off. No opens are recorded.</strong>
        {/if}
      </section>
    {/if}
    {#if selecting}
      <div class="selection">
        <strong role="status">{selectedCount} selected</strong>
        <button class="ghost" onclick={() => {++selectionVersion; matching=null; chosen=new Set(items.map(x => x.id));}}>Select loaded ({items.length})</button>
        {#if total>items.length && !semantic}
          <button class="ghost" disabled={pending || working} onclick={selectAll}>Select all results ({total})</button>
        {/if}
        <button class="ghost" title="Select 1–8 resources" disabled={!!matching || !chosen.size || chosen.size>8 || working}
          onclick={()=>show("Ask selected sources")}>Ask selected</button>
        <button class="primary" disabled={!selectedCount || working} onclick={() => {bulkText = ""; show("Organize");}}>Organize</button>
        <button class="round" title="Clear selection" onclick={clearSelection}><X /></button>
      </div>
    {/if}
    <div aria-busy={busy || loading}>
    {#if failed}
      <div class="empty" role="alert">
        <strong>Could not load this view</strong>
        <p>{failed}</p>
        <button class="primary" aria-disabled={pending} onclick={() => {
          if (!pending) { loading = true; void refresh(); }
        }}>Try again</button>
      </div>
    {:else if busy || loading}
      <div class={["skeletons", layout, { dense }]} aria-hidden="true">
        {#each {length:8}}<article><div class="picture"></div><div class="body"><i></i><i></i><i></i></div></article>{/each}
      </div>
    {:else if groupsView}
      <Collections bind:this={collections} bind:expanded={expandedProjects}
        {groups} {say} changed={scheduleRefresh} open={enterCollection} />
      <CollectionCards {groups} open={enterCollection} />
    {:else}
      {#if tab === "Library" && !narrowed && groups.length && !selecting}
        <div class="line overview-heading">
          <h2>Collections</h2>
          <button onclick={() => go("Collections")}>See all <ArrowUpRight /></button>
        </div>
        <CollectionCards {groups} open={enterCollection} overview />
        <h2 class="saves-heading">Recent saves</h2>
      {/if}
      {#if query.trim()}
        <div class="actions search-summary">
          {#if review.some(([key]) => query.trim() === key)}
            <button class="ghost" onclick={reviewLibrary}><Activity />Library health</button>
          {/if}
          <small>{combined ? "Keyword and meaning" : meaningPending ? "Searching by meaning…" : "Keyword and field filters"}</small>
          <button class="ghost" onclick={() => show("Search tips")}>Saved searches</button>
          {#if !isSaved}
            <button class="ghost" onclick={() => setSearches([{query: query.trim(),semantic}, ...searches])}>
              <Bookmark />Save query
            </button>
          {/if}
        </div>
      {/if}
      {#if suggestion}
        <button class="ghost" onclick={() => {remember(); query = suggestion ?? "";}}>Search for “{suggestion}”</button>
      {/if}
      {#if items.length}
        <Windowed bind:this={windowed} {items} view={layout} {dense} {total}
          pinned={pinned ?? (docked ? inspected?.id : null) ?? null}
          text={(x) => [x.title || x.url, x.evidence || blurb(x), !!x.pictureRevision]} more={async () => { if (!pending && cursor) await refresh(true); }}>
          {#snippet children(x)}
            <button class={["card", {dragged:draggedId === x.id}]} aria-pressed={selecting ? selectedCard(x.id) : undefined}
              aria-label={`${selecting ? "Select" : "Inspect"} ${x.title || x.url}, ${x.domain}`}
              aria-current={docked && !selecting && inspected?.id === x.id ? "true" : undefined}
              onfocus={() => follow(x)}
              onkeydown={e=>cardKey(e,x)}
              onpointerdown={e=>startDrag(e,x.id)}
              ondragstart={e=>e.preventDefault()}
              oncontextmenu={e=>{
                if (selecting || working) return;
                e.preventDefault();
                e.currentTarget.focus();
                show("Link actions",x);
              }}
              onpointerenter={(event) => { if (hoverable && !docked && !selecting) hover?.enter(event, x); }}
              onpointerleave={() => hover?.leave()}
              onclick={(event) => {if (event.detail && skipClick) return; if (selecting) toggle(x.id,event.shiftKey); else inspect(x);}}>
              <Picture item={x} />
              <div class="body">
                <div class="source">
                  <Favicon item={x} /><span>{[x.domain, ...sourceDetails(x).filter(f => f.length <= 40).slice(0,3)].join(" · ")}</span>
                </div>
                <strong>{x.title || x.url}</strong>
                <p>
                  {#if x.evidence}
                    {#each x.evidence.replaceAll(String.fromCharCode(3),String.fromCharCode(2)).split(String.fromCharCode(2)) as part,i}{#if i%2}<mark>{part}</mark>{:else}{part}{/if}{/each}
                  {:else}
                  {#if combined && query.trim()}Similar meaning · {/if}{blurb(x)}
                  {/if}
                </p>
                <div class="meta">
                  <span>{x.collection || x.category || x.kind}</span>{date(
                    x.date,
                  )}
                </div>
              </div>
            </button>
            {#if titleId===x.id}
              <form class="rename" onsubmit={e=>{e.preventDefault();saveTitle(x.id);}}>
                <input aria-label="Link title" required bind:this={titleInput} bind:value={titleDraft}/>
                <button title="Save title" class="round" disabled={working || !titleDraft.trim()}><Check /></button>
                <button title="Cancel rename" type="button" class="round" disabled={working} onclick={endRename}><X /></button>
              </form>
            {:else if selecting}
              <span class="mark" aria-hidden="true">{#if selectedCard(x.id)}<Check />{/if}</span>
            {:else}
            <div class="tools">
              {#if tab === "Rediscover"}
                <button class="round" title="Dismiss for {days} days" aria-label="Dismiss {x.title || x.url}"
                  onclick={() => dismissed = record("discoveryHidden",{...dismissed,[x.id]:Date.now()})}><X /></button>
              {/if}
              <button
                class="round favorite"
                aria-pressed={!!x.favorite}
                aria-disabled={!!saving[x.id]}
                aria-label={`Favorite ${x.title || x.url}`}
                title={x.favorite ? "Remove favorite" : "Favorite"}
                onclick={() => favorite(x)}
              >
                <Heart fill={x.favorite ? "#ff641c" : "none"} />
              </button><button
                class="round"
                aria-label={`${offline && x.readerKey ? "Open saved copy" : "Open original"} ${x.title || x.url}`}
                title={offline && x.readerKey ? "Open saved copy" : "Open original"}
                onclick={() => visit(x)}
              >
                <ArrowUpRight />
              </button>
              <button class="round" aria-label={`More actions for ${x.title || x.url}`}
                title="More actions" aria-haspopup="dialog" disabled={working}
                onclick={() => show("Link actions", x)}><Ellipsis /></button>
            </div>
            {/if}
          {/snippet}
        </Windowed>
      {:else}
        <div class="empty">
          <strong>{meaningPending ? "Looking for similar links…" : narrowed ? "No matching resources" : "Nothing here"}</strong>
          <p>{meaningPending ? "No keyword matches yet." : visualQuery ? "Open Visual search to index previews or try another image." : narrowed ? "Try another search or filter." : empty[tab]}</p>
          {#if visualQuery}
            <button class="ghost" onclick={() => show("Visual search")}><PictureIcon />Open visual search</button>
          {/if}
          {#if narrowed}
            <button class="ghost" onclick={() => { remember(); query = ""; kind = "All"; }}>Clear search and filters</button>
          {:else if tab === "Library" || tab === "Collections" || tab === "Recent"}
            <button class="ghost" onclick={() => show("Save links")}><Plus />Save a link</button>
          {:else if tab !== "Rediscover"}
            <button class="ghost" onclick={() => go("Library")}><Library />Browse library</button>
          {/if}
        </div>
      {/if}
      {#if cursor && items.length < total}
        <div class="page-more">
          {#if pagingError}<p role="alert">Could not load more links. {pagingError}</p>{/if}
          <button class="primary" aria-disabled={pending} aria-busy={pending}
            onclick={showMore}>{pagingError ? "Retry loading more" : "Show more"}</button>
        </div>
      {/if}
    {/if}
    </div>
  {/if}
</main>
{#if docked}
  <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
  <section class="inspector" aria-label="Inspector" tabindex="-1" bind:this={panel}>
    <div class="line">
      <h2>Inspector</h2>
      <button class="round" title="Hide inspector" onclick={() => { leaveInspector(); inspector = false; }}><X /></button>
    </div>
    {#if inspected}{@render resource(inspected)}
    {:else}<p>Select a resource to inspect it.</p>{/if}
  </section>
{/if}
</div>
{#if dragging}
  <aside class="destinations" aria-label="Drop into collection">
    <strong>Move to collection</strong>
    {#each groups as [name]}
      <div data-drop={name} class={{over:dropTarget===name}}>
        <span>{name}</span>
        {#if dropTarget === name}<ArrowDown />{/if}
      </div>
    {/each}
  </aside>
{/if}
{#if hoverable && !docked && !selecting && !dragging}<HoverPreview bind:this={hover} />{/if}
<dialog style:width={mode === "Boards" ? "min(1400px, 96vw)" : undefined} bind:this={dialog} oncancel={(event) => { if (transferProgress || (mode==="Trash" && working)) event.preventDefault(); else mode = ""; }}>
  <div class="line">
    <h2>{mode}</h2>
    <button disabled={!!transferProgress || (mode==="Trash" && working)} title="Close" class="round" onclick={close}><X /></button>
  </div>
  {#if transferProgress}
    <p role="status">
      {transferProgress[1] ? "Transferring links…" : "Preparing transfer…"}
    </p>
    {#if transferProgress[1]}
      <progress aria-label="Transfer progress" max={transferProgress[1]} value={transferProgress[0]}></progress>
      <small>{transferProgress[0]} of {transferProgress[1]} links</small>
    {/if}
    <button class="ghost" onclick={() => invoke("cancel_transfer")}>Cancel transfer</button>
  {:else if mode === "Boards"}
    <Boards ids={[...chosen]} />
  {:else if mode === "Ask selected sources"}
    <Research customReady={!!ai?.researchModel} ids={[...chosen]} ready={!!ai?.ready} inspect={(id)=>{
      const source=items.find(x=>x.id===id);
      if(source) show("Resource",source);
      else error="That source is no longer in this view.";
    }} />
  {:else if mode === "Quick search"}
    <label>Find a resource
      <input bind:value={phrase} onkeydown={quickKeys} placeholder="Title, tag, URL or notes"
        role="combobox" aria-expanded="true" aria-controls="quick-results"
        aria-activedescendant={hits.length ? "quick-" + activeHit : undefined} />
    </label>
    <div id="quick-results" role="listbox" aria-label="Local results">
      {#each hits as item,i (item.id)}
        <button role="option" tabindex="-1" id={"quick-" + i} class="option quick-result" aria-selected={i === activeHit}
          onclick={() => show("Resource",item)}>{item.title || item.url}<small>{item.domain}</small></button>
      {:else}<p role="status">{searching ? "Searching…" : "No matches"}</p>{/each}
    </div>
    <!-- WebKit on macOS skips buttons on Tab unless tabindex is explicit. -->
    {#if hit}
      <small>↑ ↓ to choose · Enter to inspect · {modKey}Enter to open · Tab for actions</small>
      <div class="actions quick-actions" role="group" aria-label={"Actions for " + (hit.title || hit.url)}>
        <button tabindex="0" class="ghost" onclick={() => copyLink(false, hit)}>Copy URL</button>
        <button tabindex="0" class="ghost" onclick={() => copyLink(true, hit)}>Copy Markdown</button>
        <button tabindex="0" class="ghost" disabled={working}
          onclick={() => organize("favorite", String(!hit.favorite), [hit.id])}>
          {hit.favorite ? "Unfavorite" : "Favorite"}
        </button>
        <button tabindex="0" class="ghost" onclick={() => show("Edit resource", hit)}>Edit</button>
        <button tabindex="0" class="ghost" onclick={() => { bulkText = ""; show("Add tags", hit); }}>Add tags</button>
        <button tabindex="0" class="ghost" onclick={() => { bulkText = ""; show("Choose collection", hit); }}>Collection</button>
        <button tabindex="0" class="ghost" onclick={() => show("Move to Trash?", hit)}>Move to Trash</button>
      </div>
    {/if}
    <div class="actions">
      <button tabindex="0" class="ghost" onclick={() => show("Save links")}><Plus />Save links</button>
      <button tabindex="0" class="ghost" onclick={pasteLinks}>Paste links</button>
      {#if canUndo}<button tabindex="0" class="ghost" onclick={() => organize("undo")}>Undo</button>{/if}
    </div>
  {:else if mode === "Add tags" || mode === "Choose collection"}
    <p>{current.title || current.url}</p>
    <form onsubmit={(event) => {
      event.preventDefault();
      if (bulkText.trim() && current.id)
        organize(filing ? "collection" : "tags", bulkText, [current.id]);
    }}>
      <label>{filing ? "New or existing collection" : "Tags, separated by commas"}
        <input required list={filing ? "quick-collections" : undefined} bind:value={bulkText} />
      </label>
      {#if filing}
        <datalist id="quick-collections">
          {#each groups as [g]}<option value={g}></option>{/each}
        </datalist>
      {/if}
      <button class="primary" disabled={working || !bulkText.trim()}>
        {filing ? "Move to collection" : "Add tags"}
      </button>
    </form>
  {:else if mode === "Save links" || mode === "Edit resource"}
    <form
      onsubmit={(e) => {
        e.preventDefault();
        act(current.id ? "edit" : "add", { id: current.id, input: current });
      }}
    >
      {#if !current.id}<label>
          Links<textarea
            required
            rows="4"
            style="min-height: 105px"
            spellcheck="false"
            placeholder="Paste one or more links, separated by spaces or new lines"
            bind:value={current.url}
            onkeydown={(e) => {
              if (
                e.key === "Enter" &&
                !e.shiftKey &&
                (e.metaKey || e.ctrlKey)
              ) {
                e.preventDefault();
                e.currentTarget.form?.requestSubmit();
              }
            }}></textarea>
          {#if linkCount > 1}<small>
              Collection, tags and note apply to all new links.
            </small>{/if}
        </label>
        <small role="status">{#if siteLimit}Website rules: {siteLimit > 1 ? "no automatic requests" : "no browser previews"} for {linkCount > 1 ? "some of these links" : "this link"}.{/if}</small>
      {:else}<label>Title<input bind:value={current.title} /></label><label>
          Description<textarea bind:value={current.description}></textarea>
        </label>
        <label>Summary<textarea bind:value={current.summary}></textarea></label>
        <label>Topic<input bind:value={current.category} /></label>{/if}
      <label>
        Collection<input
          list="topics"
          placeholder="Optional"
          bind:value={current.collection}
        />
      </label><datalist id="topics">
        {#each groups as [g]}<option value={g}></option>{/each}
      </datalist>
      <label>
        Tags<input
          placeholder="Separate with commas"
          bind:value={current.tags}
        />
      </label>
      <label>
        Note<textarea
          placeholder="What made this worth saving?"
          bind:value={current.notes}></textarea>
      </label>
      {#if current.id}
        <label>Reading status
          <select bind:value={current.reading}>
            <option value="unread">Unread</option>
            <option value="reading">Reading</option>
            <option value="read">Read</option>
          </select>
        </label>
        {#each current.highlights ?? [] as highlight}
          <Quote {highlight} />
          <label>Annotation · {date(highlight.captured)}
            <textarea bind:value={highlight.annotation}></textarea>
          </label>
        {/each}
        <Suggestions id={current.id} domain={current.domain ?? ""} folder={current.collection ?? ""}
          apply={(field,value) => {
            if (field === "tags") {
              const tags = (current.tags ?? "").split(",").map(t => t.trim()).filter(Boolean);
              if (!tags.some(t => t.toLowerCase() === value.toLowerCase())) current.tags = [...tags,value].join(", ");
            } else {
              current[field] = value;
              if (field === "category") current.confirmTopic = true;
            }
          }} />
      {/if}
      <button class="primary" disabled={working || (!current.id && !linkCount)}>
        <Check />{working ? "Saving…" : current.id
          ? "Save changes"
          : linkCount > 1
            ? `Save ${linkCount} links`
            : "Save link"}
      </button>
    </form>
  {:else if mode === "Resource"}
    {@render resource(current)}
  {:else if mode === "Link actions" && current.id}
    <p>{current.title || current.url}</p>
    <button class="option" onclick={()=>rename(current.id!,current.title || "")}>Rename <kbd>F2</kbd></button>
    <button class="option" onclick={()=>{bulkText="";show("Choose collection",current);}}>Move to collection <kbd>M</kbd></button>
    <button class="option" onclick={()=>show("Edit resource",current)}>Edit details</button>
    <button class="option" onclick={()=>show("Move to Trash?",current)}>Move to Trash <kbd>Delete</kbd></button>
  {:else if mode === "Organize"}
    <p>{selectedCount} selected. Shift-click cards to select a range.</p>
    <button class="option" disabled={!!matching || working || offline || switching || chosen.size>1000}
      onclick={()=>act("retry",{ids:[...chosen]})}>Retry incomplete links in selection</button>
    <small>Up to 1,000 links. Stash may contact the selected sites. Private addresses are skipped.</small>
    {#if !matching && chosen.size===2}
      <button class="option" disabled={working} onclick={() => previewMerge([...chosen])}>Review merge</button>
    {/if}
    <div class="actions">
      <button class="ghost" disabled={working} onclick={() => organize("favorite","true")}>Favorite</button>
      <button class="ghost" disabled={working} onclick={() => organize("favorite","false")}>Unfavorite</button>
    </div>
    <label>Collection or comma-separated tags<input bind:value={bulkText} /></label>
    <div class="actions">
      <button class="ghost" disabled={working || !bulkText.trim()} onclick={() => organize("collection",bulkText)}>Move to collection</button>
      <button class="ghost" disabled={working || !bulkText.trim()} onclick={() => organize("tags",bulkText)}>Add tags</button>
      <button class="ghost" disabled={working} onclick={() => show("Move to Trash?")}><Trash2 />Move to Trash</button>
    </div>
  {:else if mode === "Review merge" && plan}
    <h3>Keep and update</h3>
    <strong>{plan.keep.title}</strong>
    <p>{plan.keep.url}</p>
    <h3>Copy details from</h3>
    <strong>{plan.other.title}</strong>
    <p>{plan.other.url}</p>
    <button class="ghost" disabled={working} onclick={() => plan && previewMerge([plan.other.id,plan.keep.id])}>Swap links</button>
    <h3>After merging</h3>
    <p>{plan.result.favorite ? "Favorite · " : ""}{plan.keep.collection || "No collection"} · {plan.result.tags || "No tags"}</p>
    <p style="white-space: pre-wrap">{plan.result.notes || "No notes"}</p>
    {#each plan.result.highlights ?? [] as highlight}
      <Quote {highlight} />
      <p style="white-space: pre-wrap">{highlight.annotation}</p>
    {/each}
    {#if plan.same}
      <p>Only tracking parameters differ. Each link keeps its own preview, collection and offline copies. Trash stays on this device and is excluded from backups.</p>
      <label class="line"><input type="checkbox" disabled={working} bind:checked={discardCopy} style="width:auto" />Move the second link to Trash after merging</label>
    {:else}
      <p>These URLs differ. Both links stay in the library. Check that the copied quotes belong with the first link.</p>
    {/if}
    <button class="primary" disabled={working} onclick={commitMerge}>{discardCopy ? "Merge and move second to Trash" : "Merge into first and keep both"}</button>
  {:else if mode === "Move to Trash?"}
    <p>Move {current.id ? current.title || current.url : selectedCount + " resources"} to Trash? Restore from Settings before permanent deletion. Trash stays on this device and is excluded from backups.</p>
    <button tabindex="0" class="primary" disabled={working} onclick={() => organize("trash","",current.id ? [current.id] : undefined)}>Move to Trash</button>
  {:else if mode === "Trash"}
    <Trash bind:busy={working} restore={id=>organize("restore","",[id])}
      changed={deleted=>{if(deleted){canUndo=false; undoNotice="";}}}/>
  {:else if mode === "Visual search"}
    <!-- Recompute snippets too. Clearing OCR doesn't change link revisions. -->
    <Visual changed={()=>{if (query.trim()) navigation++}} source={current.id} inspect={(item:Item)=>show("Resource",item)} />
  {:else if mode === "Private collections"}
    <PrivateCollections lock={close} />
  {:else if mode === "Export encrypted backup" || mode === "Restore encrypted backup"}
    <EncryptedBackup exporting={mode === "Export encrypted backup"}
      transfer={passphrase => act("transfer", { export: mode === "Export encrypted backup", passphrase })} />
  {:else if mode === "Scheduled backups"}
    <Snapshots restore={snapshot => act("transfer",{export:false,snapshot})}/>
  {:else if mode === "Desktop updates"}
    <AppUpdate result={offline || switching ? { status: "offline" } : updateStatus} error={updateError}
      automatic={automaticUpdates} setAutomatic={setAutomaticUpdates}
      check={checkUpdate} open={openUpdate} defer={deferUpdate} install={installUpdate}
      installing={installingUpdate} installed={installedUpdate} progress={updateProgress}
      restart={restartUpdate} {restarting}/>
  {:else if mode === "Lock protected library" && preferences.beforeLock}
    <p>Stash will quit and ask macOS to lock the entire encrypted volume. Close other apps and integrations using it first. If the volume is busy, it may stay unlocked.</p>
    <p>To reopen your library, unlock the volume in Disk Utility and launch Stash.</p>
    <button class="option" disabled={working} onclick={lockLibrary}><LockKeyhole />Lock volume and quit</button>
    <button class="option" disabled={working} onclick={() => show("Settings")}>Cancel</button>
  {:else if mode === "Settings"}
    {#if preferences.beforeLock}
      <button class="option" disabled={working || installingUpdate} onclick={() => show("Lock protected library")}><LockKeyhole />Lock and quit…</button>
    {/if}
    <button class="option" onclick={() => showUpdate(true)}><Download />Check for Updates…</button>
    <button class="option" disabled={working} onclick={() => show("Trash")}><Trash2 />Trash</button>
    {#if canUndo}<button class="option" disabled={working} onclick={() => organize("undo")}>Undo last organization change</button>{/if}
    <button class="option" onclick={() => (dark = !dark)}>
      {#if dark}<Sun />Light theme{:else}<Moon />Dark theme{/if}
    </button>
    <button class="option" onclick={()=>show("Visual search")}><PictureIcon />Visual search</button>
    <button class="option" onclick={reviewLibrary}><Activity />Library health</button>
    <button class="option" onclick={()=>show("Offline reader")}><Library />Offline reader</button>
    <button class="option" onclick={() => show("Import bookmarks")}>
      <Download />Import bookmarks
    </button>
    <button class="option" onclick={() => show("Private collections")}><Lock />Private collections</button>
    <button class="option" onclick={() => show("Export encrypted backup")}>
      <Upload />Export encrypted backup
    </button>
    <button class="option" onclick={() => act("transfer", { export: true })}>
      <Upload />Export backup with previews (unencrypted)
    </button>
    <button class="option" onclick={() => show("Scheduled backups")}><Upload />Scheduled backups</button>
    <button class="option" onclick={() => show("Network access")}>
      <Globe />Network access · {offline ? "Offline" : "Online"}
    </button>
    <button class="option" onclick={() => show("On-device AI")}>
      <Sparkles />On-device AI
    </button>
    <button class="option" onclick={() => show("Browser extension")}>
      <Puzzle />Browser extension
    </button>
    <button class="option" onclick={launch}><Search />Quick search · {modKey}Shift+P</button>
    <button class="option" onclick={() => show("Search tips")}>
      <Command />Shortcuts and saved searches
    </button>
  {:else if mode === "Offline reader"}
    <Reader id={current.id ?? 0} title={current.title || current.url || ""} changed={() => refresh()} />
  {:else if mode === "Network access"}
    <p>When online, Stash visits saved sites and image hosts for previews. Offline mode stops a running browser preview or model download, waits for other active requests to finish, blocks new previews, website launches and model downloads, and stays on after restart.</p>
    <p>Local search, edits and backups still work. Browser extensions have separate screenshot settings. Resume to process queued links.</p>
    <button class="primary" disabled={switching} onclick={() => networkMode(!offline)}>
      {switching ? (offline ? "Resuming…" : "Pausing…") : offline ? "Resume network access" : "Work offline"}
    </button>
    <PreviewQueue />
    <SiteRules />
  {:else if mode === "On-device AI"}
    <p>
      Writes short summaries, picks topics and finds links by meaning. It is
      free, needs no account and runs on this computer. Works best with English
      text.
    </p>
    {#if aiStatusError}
      <p role="alert">Could not check AI status. {aiStatusError}</p>
      <button class="ghost" onclick={checkAI}>Retry AI status</button>
    {:else if ai?.ready}<p><Check /> Ready</p>
    {:else if ai?.running}{@render progress(ai)}
      <p>You can close this and keep using Stash while it downloads.</p>
    {:else if ai}
      <p>
        Downloads {gb(ai.total)} GB once. If the connection drops, setup continues
        from where it stopped.
      </p>
      {#if aiSetupError || ai.error}<p role="alert">{aiSetupError || ai.error}</p>{/if}
      <button class="primary" disabled={offline || switching || startingAI} onclick={setupAI}>
        <Download />{startingAI ? "Starting…" : ai.done ? "Resume setup" : "Set up AI"}
      </button>
    {/if}
    <AiPower />
  {:else if mode === "Browser extension"}
    <ol>
      <li>
        Click <b>Connect Chrome</b>. Stash opens a window with the
        <b>Stash Extension</b> folder.
      </li>
      <li>
        In Chrome, open <code>chrome://extensions</code> and turn on
        <b>Developer mode</b>.
      </li>
      <li>
        Drag the folder onto that page, or choose <b>Load unpacked</b> and select it.
      </li>
    </ol>
    <p>
      Click the extension on a website to save its URL and a screenshot of the
      visible tab locally. This may include private information.
    </p>
    <button class="primary" onclick={() => act("connect")}>
      Connect Chrome
    </button>
  {:else if mode === "Library health"}
    {#if report}
      <p>{(report.previewBytes / 1048576).toFixed(1)} MiB of previews in the active library. This local scan uses saved information only. Counts may overlap.</p>
      {#each review as [key, label]}
        <button class="option" disabled={!report[key]} onclick={() => runSearch({query:key,semantic:false})}>
          <span style="flex:1">{label}</span><strong>{report[key]}</strong>
        </button>
      {/each}
      <p>{(report.reusableBytes / 1048576).toFixed(1)} MiB of database space available for reuse. Moving a link to Trash keeps its data on disk.</p>
      <p>Exact URLs are skipped when saving. For repeated titles, select two links and choose Organize → Review merge. Distinct addresses are kept.</p>
      {#if report.pairs.length}
        <h3>Matching URLs after removing tracking parameters</h3>
        <small>Up to 20 pairs. Choose a pair to review.</small>
        {#each report.pairs as pair}
          <button class="option" disabled={working} onclick={() => previewMerge(pair.ids)}>{pair.url}</button>
        {/each}
      {/if}
    {:else if !error}
      <p role="status">Checking local records…</p>
    {/if}
  {:else if mode === "Search tips"}
    <h3>Global quick search</h3>
    <p>Bring Stash forward from another app while it is running. Choose Off to release the shortcut.</p>
    <div class="actions">
      {#each ["","J","U","L"] as key}
        <button disabled={registering} class={launchKey === key ? "primary" : "ghost"}
          aria-pressed={launchKey === key} onclick={() => configure(key)}>
          {key ? modKey + "Shift+" + key : "Off"}
        </button>
      {/each}
    </div>
    <button class="option" aria-pressed={keepQueries} onclick={()=>{
      keepQueries=!keepQueries;
      preferences.setItem("keepQueries", keepQueries?"yes":"no");
      if(!keepQueries) forgetRecent();
    }}>Remember recent searches · {keepQueries?"On":"Off"}</button>
    <small>Keep up to ten queries locally when inspecting a result. Turning this off clears them.</small>
    <button class="option" disabled={!track} aria-pressed={rankOpened} onclick={()=>{
      rankOpened = !rankOpened;
      preferences.setItem("rankOpened", rankOpened ? "yes" : "no");
    }}>Prefer recently opened matches · {rankOpened ? "On" : "Off"}</button>
    <small>{track ? "Boost keyword matches opened in the last 30 days." : "Enable Remember opens in Rediscover preferences to use this."}</small>
    {#if recentQueries.length}
      <h3>Recent searches</h3>
      {#each recentQueries as recentQuery}
        <button class="option saved-query" onclick={()=>runSearch(recentQuery)}>
          {#if recentQuery.semantic}<Sparkles />{/if}{recentQuery.query}
        </button>
      {/each}
      <button class="ghost" onclick={forgetRecent}>Clear recent searches</button>
    {/if}
    {#if searches.length}
      <h3>Saved searches</h3>
      {#each searches as saved}
        <div class="line">
          <button class="option saved-query" onclick={() => runSearch(saved)}>
            {#if saved.semantic}<Sparkles />{/if}{saved.query}
          </button>
          <button class="round" aria-label={`Forget query ${saved.query}`} onclick={() => setSearches(searches.filter(x => x !== saved))}><X /></button>
        </div>
      {/each}
    {/if}
    <p>
      {modKey}N saves one or more links. {modKey}K focuses search.
    </p>
    <p>
      Search across saved details, indexed screenshots and offline articles. Use ocr:launch or reader:launch to narrow the source. Try ~guide for synonyms. Use color:blue or similar:42 for an indexed preview color or a layout like link 42. Filter with site:example.org, tag:design, type:video, topic:art, collection:work, note:idea or meta:rust for source details such as a language. Combine these with has:code, is:tracking, has:highlights, is:unread, is:reading, is:read, is:broken, is:private, has:notes, has:preview, no:preview, after:2025-01-01 or before:2026-01-01. Dates use UTC. Select the sparkle in the search
      field to combine keyword matches with local similarity. Keyword search still works when the model is unavailable.
    </p>
    <p>
      Try <code>duration:&lt;10m</code> or <code>duration:&gt;=1h</code> for known runtimes.
      Use <code>~guide</code> to include tutorials and walkthroughs. Other synonym groups include ~photo, ~developer, ~movie, ~colour and ~favourite.
    </p>
  {:else if mode === "Import bookmarks"}
    <button class="option" onclick={() => show("Restore encrypted backup")}>
      <Download />Restore encrypted backup
    </button>
    <p>
      Choose a browser bookmarks HTML file, a .stash backup or a legacy Stash JSON backup.
      Browser folders become collection paths such as Work / Reading. Existing URLs keep their collection. Stash visits new websites to fetch previews.
      Stash shows new links, duplicates and folders before it saves anything. Your browser bookmarks stay unchanged.
    </p>
    <button
      disabled={working}
      class="primary"
      onclick={() => act("transfer", { export: false })}
    >
      {working ? "Importing…" : "Choose file"}
    </button>
  {/if}
  {#if error}<p role="alert">{error}</p>{/if}
  <!-- An open dialog makes the page status below inert. -->
  <div role="status" aria-atomic="true">{message}</div>
</dialog>
<div class="action-feedback">
  <div class="action-notice" role="status" aria-atomic="true">{message}</div>
  <div role="status" class="sr-only" aria-atomic="true">
    {#key undoRevision}{undoNotice ? undoNotice + ". Undo available." : ""}{/key}
  </div>
  {#if undoNotice}
    <div class="undo-notice">
      <span>{undoNotice}</span>
      <button disabled={working} onclick={() => organize("undo")}>Undo</button>
      <button class="round" aria-label="Dismiss notification" disabled={working} onclick={dismissUndoNotice}><X /></button>
    </div>
  {/if}
</div>

{#if prompt}
  <section class="update-prompt" aria-label="Stash update">
    <div class="line">
      <Download size={19} aria-hidden="true" />
      <strong role="status">Stash {prompt} is available</strong>
      <button class="prompt-details" onclick={() => showUpdate(false)}>Details</button>
    </div>
    <div class="line">
      <button class="primary" onclick={acceptPrompt}>Download and install</button>
      <button class="ghost" onclick={() => deferUpdate(prompt, false)}>Remind me later</button>
    </div>
  </section>
{/if}

<style>
  .update-prompt {
    position: fixed;
    right: 20px;
    bottom: 20px;
    z-index: 30;
    max-width: calc(100vw - 40px);
    padding: 16px;
    background: var(--bg);
    color: var(--text);
    border: 1px solid var(--edge);
    border-radius: 18px;
    box-shadow: 0 8px 36px #0002;
  }
  .update-prompt .line { gap: 10px; flex-wrap: wrap; }
  .update-prompt .line + .line { margin-top: 12px; }
  .update-prompt button { font-size: 14px; height: 38px; padding: 0 14px; }
  .update-prompt .prompt-details { margin-left: auto; height: 28px; padding: 0 4px; text-decoration: underline; }
</style>
