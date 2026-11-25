import React from "react";
import ReactDOM from "react-dom/client";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import App from "./App";
import Settings from "./Settings";
import Welcome from "./Welcome";
import Capture from "./Capture";
import Points from "./Points";
import "./index.css";

const label = getCurrentWindow().label;

// Uncaught errors in any window go to the diagnostics log (Settings → About → Open log folder).
const report = (message: string) => invoke("log_frontend", { level: "error", message: `${label}: ${message}` }).catch(() => {});
window.addEventListener("error", (e) => report(e.message || String(e.error)));
window.addEventListener("unhandledrejection", (e) => report(String(e.reason)));

const root = document.documentElement;
const overlay = label === "capture" || label === "pointer";
root.dataset.window = label === "settings" || label === "welcome" || overlay ? label : "popup";

type ThemePref = "system" | "light" | "dark";

if (!overlay) {
  let pref: ThemePref = "system";
  let osDark = matchMedia("(prefers-color-scheme: dark)").matches;

  const applyTheme = (live: boolean) => {
    const next = pref === "system" ? (osDark ? "dark" : "light") : pref;
    if (root.dataset.theme === next) return;
    if (live) {
      root.dataset.theming = "";
      window.setTimeout(() => delete root.dataset.theming, 220);
    }
    root.dataset.theme = next;
  };

  applyTheme(false);

  const scheme = matchMedia("(prefers-color-scheme: dark)");
  scheme.addEventListener("change", (e) => {
    osDark = e.matches;
    applyTheme(true);
  });

  const win = getCurrentWindow();
  win
    .theme()
    .then((theme) => {
      if (theme) {
        osDark = theme === "dark";
        applyTheme(false);
      }
    })
    .catch(() => {});
  win
    .onThemeChanged(({ payload }) => {
      osDark = payload === "dark";
      applyTheme(true);
    })
    .catch(() => {});

  invoke<ThemePref>("get_theme")
    .then((saved) => {
      pref = saved;
      applyTheme(false);
    })
    .catch(() => {});

  listen<ThemePref>("aside-theme-changed", (e) => {
    pref = e.payload;
    applyTheme(true);
  }).catch(() => {});

  const reduce = matchMedia("(prefers-reduced-motion: reduce)");
  const setReduce = () => (reduce.matches ? (root.dataset.reduce = "") : delete root.dataset.reduce);
  setReduce();
  reduce.addEventListener("change", setReduce);
}

const page = {
  settings: <Settings />,
  welcome: <Welcome />,
  capture: <Capture />,
  pointer: <Points />,
}[label] ?? <App />;

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(<React.StrictMode>{page}</React.StrictMode>);
