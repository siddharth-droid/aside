# Aside

AI answers at the edge of Windows. Select anything in any app, press your trigger, read the answer in place, and get back to work.

Website: [aside.siddharthnegi.dev](https://aside.siddharthnegi.dev/)
Windows installer: [Latest release](https://github.com/siddharth-droid/aside/releases/latest)

## What Aside does

Aside docks a small frosted-glass orb at the edge of your screen so you can ask quick questions without switching windows or tabs.

- **Summon from anywhere:** low-level Win32 keyboard and mouse hooks let you bind any shortcut (including extra mouse buttons like `Alt + Mouse 5` or Middle Click).
- **Context only by consent:** your current text selection comes along on summon. Drag the orb onto any region of the screen to capture it, or drop text, images, or files directly onto the orb. Aside never watches your screen in the background.
- **Act in place:** press `Enter` to auto-infer what you need (explain, fix an error, translate, or rewrite), copy the answer, or replace your selection directly inside the app you came from.
- **Show me:** for where-is and how-to questions on a captured region, Aside lights up the exact elements to click on your real screen, step by step, in a click-through overlay.
- **Push-to-talk voice:** hold your trigger to speak. Speech is transcribed locally on your PC using `whisper.cpp` (`whisper-rs` + `cpal`) and audio is never stored or uploaded.
- **Local memory:** remembers how you like answers and what you work on in a plain local file that you can read, edit, clear, or disable in Settings.

## Built natively with Rust and Tauri 2

Aside is a native Windows desktop app built with Rust and Tauri 2 rather than Electron.

- **Optimized release binary:** compiled with `lto = true`, `opt-level = 3`, `codegen-units = 1`, `panic = "abort"`, and `strip = true`, using Windows WebView2 instead of bundling Chromium.
- **Direct Win32 integration:** global input hooks (`trigger.rs`), click-through multi-monitor overlay strip (`popup.rs`), DWM/GDI region capture (`capture.rs`), selection read and in-place paste (`selection.rs`), and Windows Credential Manager storage (`credentials.rs`).
- **Custom WebGL2 orb:** lightweight frosted-glass orb (`OrbGL`) that follows Windows light/dark mode and reflects live model mood states while answers stream over SSE.
- **Signed auto-updates:** packaged as a Windows NSIS installer with signed updates via `tauri-plugin-updater`.

## Providers and privacy

Bring your own key, or run locally for free. No account, no subscription, and zero bytes sent to Aside.

- **Supported providers:** OpenAI, Claude (Anthropic), Gemini, Grok (xAI), DeepSeek, OpenRouter, local Ollama, and custom OpenAI-compatible endpoints.
- **Optional tools:** separate vision model configuration and optional Tavily web search.
- **Key storage:** API keys are stored in Windows Credential Manager. Conversations stay in memory until New chat or exit.

## Repository layout

- `tauri-app/src-tauri/src/` : Rust backend (Win32 hooks, overlay hit-testing, GDI capture, Whisper voice, Credential Manager, SSE streaming providers, memory curator, updater)
- `tauri-app/src/` : React + TypeScript frontend (popup panel, WebGL2 orb, capture frame, click-target overlay, Settings, Welcome)
- `PRODUCT.md` : product spec, principles, and roadmap
- `docs/` : UI design tokens (`design.md`) and orb specification (`mascot.md`)

## Development

Requires Windows 10/11, Node.js 22+, Rust stable (`x86_64-pc-windows-msvc`), the [Tauri 2 Windows prerequisites](https://v2.tauri.app/start/prerequisites/), and LLVM (`LIBCLANG_PATH` set for `whisper-rs`).

```sh
cd tauri-app
npm install
npm run tauri dev
```

Build the Windows NSIS installer:

```sh
cd tauri-app
npm run tauri build -- --bundles nsis
```
