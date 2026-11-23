import React from "react";
import ReactDOM from "react-dom/client";
import { getCurrentWindow } from "@tauri-apps/api/window";
import App from "./App";
import Settings from "./Settings";
import Capture from "./Capture";
import Points from "./Points";
import "./index.css";

const label = getCurrentWindow().label;
const isSettings = label === "settings";
const isCapture = label === "capture";
const isPointer = label === "pointer";

if (isCapture || isPointer) {
  document.documentElement.dataset.window = label;
} else if (!isSettings) {
  const root = document.documentElement;
  root.dataset.window = "popup";

  const setTheme = (dark: boolean, live: boolean) => {
    const next = dark ? "dark" : "light";
    if (root.dataset.theme === next) return;
    if (live) {
      root.dataset.theming = "";
      window.setTimeout(() => delete root.dataset.theming, 250);
    }
    root.dataset.theme = next;
  };
  const scheme = matchMedia("(prefers-color-scheme: dark)");
  setTheme(scheme.matches, false);
  scheme.addEventListener("change", (e) => setTheme(e.matches, true));
  const win = getCurrentWindow();
  win
    .theme()
    .then((theme) => theme && setTheme(theme === "dark", false))
    .catch(() => {});
  win.onThemeChanged(({ payload }) => setTheme(payload === "dark", true)).catch(() => {});

  const reduce = matchMedia("(prefers-reduced-motion: reduce)");
  const setReduce = () => (reduce.matches ? (root.dataset.reduce = "") : delete root.dataset.reduce);
  setReduce();
  reduce.addEventListener("change", setReduce);
}

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>{isSettings ? <Settings /> : isCapture ? <Capture /> : isPointer ? <Points /> : <App />}</React.StrictMode>,
);
