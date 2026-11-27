# Aside (Tauri app)

Native Windows desktop app source for [Aside](https://aside.siddharthnegi.dev/). See the [root README](../README.md) for the full feature overview, architecture, and privacy model.

## Development

Requires Windows 10/11, Node.js 22+, Rust stable, the Tauri 2 Windows prerequisites, and LLVM (`LIBCLANG_PATH` for `whisper-rs`).

```sh
npm install
npm run tauri dev
```

Build the NSIS installer:

```sh
npm run tauri build -- --bundles nsis
```
