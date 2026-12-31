type Write = (key:string, value:string|null) => Promise<void>;
type Preferences = Pick<Storage, "getItem" | "setItem" | "removeItem"> & { beforeLock?: () => Promise<void> };

export function protectedStore(initial: Record<string,string>, write: Write, failed: () => void): Preferences {
  // A fresh protected library has no access to the user's previous update opt-out.
  const values = new Map(Object.entries({ automaticUpdates: "off", ...initial }));
  const pending = new Map<string,string|null>();
  let running: Promise<void>|undefined;
  const unsaved = new Set<string>();
  async function flush() {
    // Serialize writes so older edits cannot overwrite newer board notes.
    while (pending.size) {
      const [key,value] = pending.entries().next().value!;
      pending.delete(key);
      try { await write(key,value); unsaved.delete(key); }
      catch { unsaved.add(key); failed(); await Promise.resolve(); }
    }
    running = undefined;
  }
  function change(key:string, value:string|null) {
    if ((values.get(key) ?? null) === value) return;
    if (value === null) values.delete(key);
    else values.set(key,value);
    pending.set(key,value);
    if (!running) running = flush();
  }
  return {
    async beforeLock() {
      while (running) await running;
      if (unsaved.size) throw new Error("Some edits could not be saved. Check the volume and retry those edits before locking.");
    },
    getItem: key => values.get(key) ?? null,
    setItem: change,
    removeItem: key => change(key,null)
  };
}

export let preferences: Preferences;
export function initializePreferences(store: Preferences) {
  preferences = store;
}
