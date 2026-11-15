import React from "react";
import ReactDOM from "react-dom/client";
import { invoke } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import App from "./App";
import Settings from "./Settings";
import "./index.css";

type Appearance = { accentDark: string; accentLight: string };

/** Windows accent colour for the popup; the CSS fallbacks stay if this fails. */
async function applyAppearance() {
  const root = document.documentElement;
  root.dataset.window = "popup";
  try {
    const appearance = await invoke<Appearance>("get_appearance");
    root.style.setProperty("--accent-for-dark", appearance.accentDark);
    root.style.setProperty("--accent-for-light", appearance.accentLight);
  } catch {}
}

const isSettings = getCurrentWindow().label === "settings";
if (!isSettings) await applyAppearance();

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>{isSettings ? <Settings /> : <App />}</React.StrictMode>,
);
