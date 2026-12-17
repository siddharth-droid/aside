# Product

<!-- impeccable:product-schema 1 -->

## Platform

web

Windows desktop app built with Tauri 2 (React webview). It behaves like part of Windows (summon, dismiss, keyboard, system theme) but carries its own visual identity: the Aside orb (see `docs/mascot.md` and `docs/design.md`). It renders in a webview, so the platform value stays `web`.

## Users

Built for the author first, then intended for public release to other Windows users. The user is in the middle of something else: writing, reading or browsing, coding, or just wanting a quick fact. They have a question, often about something on their screen, want the answer without leaving the current app, and want to get back to work.

## Product Purpose

Quick answers without friction. Aside lives at the edge of the screen and answers short questions about whatever the user hands it, without them leaving their task. It replaces opening a browser tab or a chat app, copying context across, and copying the answer back.

Every quick question passes through six steps: summon, hand over context, ask, read, use the answer, get back to work. Aside removes friction from each:

| Step | How Aside removes the friction |
|---|---|
| Summon | One global trigger, or the orb that is always docked at the screen edge. |
| Hand over context | The text selection comes along automatically; dragging the orb onto any region captures it. No copying, no describing. |
| Ask | With a selection, explain, translate and rewrite are one key each; otherwise a few words. Memory means the user never repeats who they are or how they like answers. |
| Read | Short, streamed answers, out of the orb, in the same place every time. |
| Use the answer | One key to copy, or to replace the selection in the app the user came from. |
| Get back | Esc or the trigger; the orb tucks back to the edge. |

Success means the user is back in their original task faster than any alternative would allow.

## Positioning

Five things together, which ChatGPT, Copilot or a browser tab don't offer as a set:

- **Context without effort, never without consent:** the selection comes along on summon, and dragging the orb onto something captures it. Aside never looks at the screen on its own: no active-window capture, no background watching.
- **The answer goes back where it's needed:** replace the selection with a rewrite or translation, in place, in the user's own app.
- **It remembers you:** a small, local memory of how the user likes answers and what they work on, so they never repeat themselves. Visible, editable, and off with one switch.
- **A presence with personality:** the Aside orb, docked at the screen edge, shows what it is doing and how it feels about the question. It behaves like part of Windows (instant summon, Esc to dismiss, system light/dark).
- **Bring your own key, local-first:** the user supplies their own model keys. No account, no subscription, no server of our own. Keys live in Windows Credential Manager.

## Operating Context

- **Home:** the orb is docked to the right edge of the screen, half peeking out, always on top and click-through everywhere except over the orb itself.
- **Summon:** the global trigger (low-level mouse and keyboard hooks) from any app, or a click on the orb. The orb slides out and the answer panel opens out of it, always in the same place at the right edge.
- **Selection:** text selected in the user's app when they summon comes along as context, shown in the panel so the user can see what was sent. With a selection and no question, the panel offers explain, translate and rewrite.
- **Drag to capture:** dragging the orb onto any part of the screen and dropping it captures that region as an image, then asks "what about this?" (the user can type a question too). This is the only way an image leaves the machine.
- **Drop onto the orb:** a file, image or text dropped onto the orb becomes context.
- **Using the answer:** copy, or replace the selection (pastes back into the app the user came from).
- **Follow-ups** continue the same conversation until "New chat". **Esc** or the trigger dismisses; the orb tucks back to the edge.
- A separate **Settings** window holds the trigger recorder, the API keys and the memory page.

## Memory

The one thing Aside keeps beyond a session. It removes the friction of repeating yourself ("I'm on Windows", "give me PowerShell", "keep it short").

- **What it holds:** how the user likes answers (length, format, preferred tools, tone), and facts about them and their work (stack, projects, terms they use). Nothing about where their files or data live; Aside does not read them.
- **How it learns:** while answering, the model may flag something worth remembering (a hidden tag in the reply, like the mood tag). A separate curator runs in the background when a conversation ends (New chat, or idle) and is the only thing that writes to memory. It reads the flags and the conversation and updates the memory. Answering never edits memory directly, so it doesn't fill with contradictions.
- **Staying small and current:** each entry carries the date it was last confirmed. The curator drops anything contradicted and lets entries go when they haven't been used for months. Memory has a hard cap of about one page, so the curator has to merge and prune.
- **Trust:** a local file only; it goes to the model only as context with the user's questions. Settings shows every entry in plain sentences, and the user can edit or delete any of them, clear it all, or turn memory off.

## Capabilities and Constraints

- **Text answers:** DeepSeek by default (streamed markdown), Gemini selectable in Settings. The backend has a `Provider` abstraction.
- **Images (drag to capture):** a vision model, Qwen3-VL preferred (local or via API, user's own key). DeepSeek stays for text.
- **Web search:** Tavily, optional, offered to the model as a tool when a key is present. A "Searching for …" status line shows while it runs.
- **Moods:** the reply starts with a hidden `[mood:x]` tag that Rust strips and turns into the orb's mood.
- **Trigger:** modifiers plus middle, X1 or X2 mouse button, or a key. Plain left and right clicks are rejected. Esc cancels recording.
- **Windows only** (Win32 hooks, UI Automation or clipboard for the selection, Credential Manager). Overlay windows are transparent and click-through outside the orb and panel; they cannot blur the desktop behind them.
- **Name:** **Aside** (identifier `com.sidha.aside`).
- **Undecided:** distribution channel, onboarding for first-time public users, and which vision provider ships by default.

## Roadmap

- **v1 (built):**
  1. The docked orb as Aside's home, with the answer panel opening out of it.
  2. The selection comes along on summon, with explain, translate and rewrite as one-key actions.
  3. Copy and replace-selection on answers.
  4. Drag the orb onto a region to capture it.
  5. Memory: flags, the curator, and a memory page in Settings.
- **v2 (built 23 Nov 2026):** show me. For where-is and how-to questions about a captured region, the answer lights up the things to click on the real screen, in order: a spark from the orb and a halo that hugs each element, with a short label. Clicking the lit element moves on to the next step. Points only land inside what the user captured.
- **v3 (built 24 Nov 2026): ready for other people.** Everything a stranger needs to install Aside and trust it:
  1. A Windows installer, then auto-update.
  2. First-run setup: the trigger, a key, and a short demo of selection and capture.
  3. A privacy screen that says what is sent where (selection, captures, memory).
  4. Settings restyled to match the panel.
  5. Polish: the panel folds into the orb on close, the orb can be dragged along the edge and remembers where, a concerned mood, a "translate to" language, and the strip follows the monitor in use.
  6. A download link on the website.
- **v4 (built):** voice (push-to-talk with local Whisper or cloud speech-to-text, and optional read-aloud answers).
- **v5 (built 2 Dec 2026):**
  1. **Follow-along show me:** re-check the user-captured area after each click once the UI settles, light up the next step until the task is done, optionally speak each step aloud, and keep an obvious "Guiding · Esc to stop" indicator active throughout.
  2. **Zero-key setup:** one-click OpenRouter sign-in (OAuth PKCE), live auto-detection of local models (Ollama and LM Studio, with installed model lists), and optional bridges to installed local AI CLIs (`claude`, `codex`, `gemini`).
  3. **Custom quick actions and file drop:** user-defined one-key selection actions (with optional instant replace) alongside the defaults, plus dropping files (images, code, text, PDFs) onto the orb as context.
  4. **Opt-in MCP tools with "ask first" approval:** connect local or HTTP MCP servers in Settings; read-only tools can run with a status line, while any write or untrusted tool pauses with an inline Allow / Deny confirmation inside the panel.
  5. **Memory hardening and export:** deterministic secret scrubbing before memory is written to disk (stripping API keys, tokens, JWTs and private keys), plus opening or exporting memory as plain Markdown from Settings.
- **Out:** looking at the screen without being asked (active-window capture, background watching), proactive suggestions, background cron routines, multi-bot workspaces, and acting without explicit user approval.

## Brand Commitments

- Voice (from `docs/design.md`): sentence case, no exclamation marks, no apologies, errors say what happened and what to do.
- Identity is the Aside orb: a frosted-glass pebble with a warm light inside and two eyes. It is calm, premium and restrained, never cartoonish or bouncy. Its light and eyes show what it is doing and how it feels; it reacts in under a second and never slows the user down. The orb is the one expressive element; the rest of the UI stays quiet.

## Evidence on Hand

None yet: no users, testimonials, benchmarks or logo. Future work must not invent any.

## Product Principles

1. **Never pull the user out of their task.** Every interaction is optimised for summon → answer → use → back. Judge every feature by which step's friction it removes.
2. **Context only by consent.** Aside sees what the user hands it (a selection, a dragged region, a dropped file) and nothing else.
3. **Expressive, never in the way.** Native behaviour (summon, dismiss, keyboard) with an orb that reacts; every mood has a state behind it, and none of them delays the answer.
4. **The user owns their keys and data.** No account, no own backend. Conversations live only until "New chat" or exit. Memory is the one exception: local, visible, editable, and off with one switch.
5. **Question and answer, nothing else.** Features that turn it into a chat app, a workspace or an agent that acts need a strong reason.
6. **Ready for strangers.** Build for the author now, but don't make choices that would block a public release, such as personal paths or setup that only the author can understand.

## Accessibility & Inclusion

Per `docs/design.md`: 4.5:1 text contrast on the panel surface in both themes, full keyboard use (every action, including explain, translate, rewrite, copy and replace, has a key), a visible focus ring, `aria-label` on icon buttons, an `aria-live` answer region, and support for reduced motion. The orb is never the only way to do anything: dragging it has a keyboard equivalent (capture a region from the panel).
