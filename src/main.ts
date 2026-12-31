import { mount } from "svelte";
import { invoke, isTauri } from "@tauri-apps/api/core";
import "@fontsource-variable/dm-sans";
import "./style.css";
import App from "./App.svelte";
import { initializePreferences, protectedStore } from "./preferences";

function warn(message: string) {
  if (document.getElementById("preferences-error")) return;
  const banner = document.createElement("div");
  banner.id = "preferences-error";
  banner.role = "alert";
  banner.textContent = message;
  document.body.prepend(banner);
}

async function start() {
  try {
    const saved = isTauri() ? await invoke<Record<string,string>|null>("protected_preferences") : null;
    initializePreferences(saved === null ? localStorage : protectedStore(saved,
      (key,value) => invoke("save_protected_preference",{key,value}),
      () => warn("Some protected settings or board edits could not be saved. Check the library volume before quitting.")));
  } catch {
    warn("Stash could not load your preferences. Check the library location and reopen Stash.");
    return;
  }
  mount(App, { target: document.getElementById("app")! });
}
void start();
