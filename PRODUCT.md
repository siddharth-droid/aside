# Product

<!-- impeccable:product-schema 1 -->

## Platform

web

Windows desktop app built with Tauri 2 (React webview). The UI's design language is Windows 11 native (see `docs/design.md`), but it renders in a webview, so the platform value stays `web`.

## Users

Built for the author first, then intended for public release to other Windows users. The user is in the middle of something else: writing, reading or browsing, coding, or just wanting a quick fact. They have a question, want the answer without leaving the current app, and want to get back to work.

## Product Purpose

A quick-answer AI popup summoned over whatever the user is doing. They ask, read the answer, and dismiss. It replaces opening a browser tab or a chat app for short questions. Success means the user is back in their original task faster than any alternative would allow.

## Positioning

Four things together, which ChatGPT, Copilot or a browser tab don't offer as a set:

- **Speed of summon:** one user-defined global trigger (a modifier plus a mouse button or key) opens the popup in place. The user never switches apps.
- **Feels native:** it looks and behaves like part of Windows (acrylic, system font, system accent colour, system theme), not like a web app.
- **Bring your own key:** the user supplies their own DeepSeek key (and an optional Tavily key for web search). No account, no subscription.
- **Privacy, local-first:** keys live in Windows Credential Manager. There is no server of our own, and the conversation lives only in memory until "New chat" or exit.

## Operating Context

- Opened from any app via the global trigger (low-level mouse and keyboard hooks). Esc or the trigger dismisses it.
- Anchored to the top-right of the work area and grows downward as answers stream in.
- Follow-up questions continue the same conversation until "New chat".
- A separate Settings window holds the trigger recorder and the API keys.

## Capabilities and Constraints

- Answers come from DeepSeek (`deepseek-flash`) as streamed markdown. The backend has a `Provider` abstraction, so other providers are possible but none are committed.
- Web search through Tavily is optional and offered to the model as a tool when a key is present. A "Searching for …" status line shows while it runs.
- Trigger: modifiers plus middle, X1 or X2 mouse button, or a key. Plain left and right clicks are rejected. Esc cancels recording.
- Windows only (Win32 hooks, Credential Manager, acrylic).
- Name: **Aside** (identifier `com.sidha.aside`).
- Undecided: distribution channel, persistent history, and onboarding for first-time public users.

## Brand Commitments

- Voice (from `docs/design.md`): sentence case, no exclamation marks, no apologies, errors say what happened and what to do.
- Identity is "a piece of Windows". The product should not carry a loud brand of its own inside the popup.

## Evidence on Hand

None yet: no users, testimonials, benchmarks, logo or name. Future work must not invent any.

## Product Principles

1. **Never pull the user out of their task.** Every interaction is optimised for summon → answer → dismiss.
2. **Native over branded.** Matching Windows matters more than standing out.
3. **The user owns their keys and data.** No account, no own backend, nothing kept beyond the session unless the user chooses it later.
4. **Question and answer, nothing else.** Features that turn it into a chat app or a workspace need a strong reason.
5. **Ready for strangers.** Build for the author now, but don't make choices that would block a public release, such as personal paths or setup that only the author can understand.

## Accessibility & Inclusion

Per `docs/design.md`: 4.5:1 text contrast over acrylic on both white and black wallpapers, full keyboard use, a visible focus ring, `aria-label` on icon buttons, an `aria-live` answer region, and support for reduced motion.
