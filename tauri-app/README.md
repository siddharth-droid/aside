# Aside

A quick-answer AI popup for Windows. Press your trigger from any app, ask, read the answer, and get back to work.

- Opens in place with a user-defined global trigger (modifier plus mouse button or key)
- Looks like part of Windows: acrylic, system font, accent colour and theme
- Bring your own DeepSeek key, plus an optional Tavily key for web search
- Keys are stored in Windows Credential Manager; conversations stay in memory only

## Development

Requires Node.js, Rust and the Tauri 2 prerequisites for Windows.

```sh
cd tauri-app
npm install
npm run tauri dev
```
