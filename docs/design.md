# Design spec: AI assistant popup

Follow this file for all UI work. If something here conflicts with a request, ask before changing it.

## Purpose

A quick-answer popup summoned over whatever the user is doing. They ask, read, and dismiss. It should feel like a piece of Windows, not a chat app or a web page.

## Principles

1. **Native first.** Real Windows glass (acrylic), the system font, the user's Windows accent colour, light/dark from the system.
2. **Question and answer, nothing else.** No chat bubbles, no cards, no avatars, no header bar.
3. **Grows from the corner.** Idle state is a single input bar. It grows downward as answers arrive. The input never moves.
4. **Accent is rare.** Only links, text cursor, focus ring, and the searching dot use the accent.
5. **Motion answers actions.** No ambient or decorative animation. Respect reduced motion.

## Stack

Tailwind CSS v4, shadcn/ui (only components actually used), Motion (`motion/react`, with LazyMotion + `domAnimation`), lucide-react icons, react-markdown + remark-gfm. Animate UI and React Bits pieces only where listed below. No other UI or animation libraries.

## Tokens

Define as CSS variables in one place and map them in Tailwind `@theme`. Never hardcode colours, sizes, or durations in components.

### Colour

| Token | Dark | Light | Use |
|---|---|---|---|
| `--glass` | `rgba(32,32,36,0.72)` | `rgba(243,243,246,0.72)` | Tint over acrylic, window background |
| `--haze` | `rgba(255,255,255,0.06)` | `rgba(0,0,0,0.04)` | Input bar fill, code blocks, button hover |
| `--haze-strong` | `rgba(255,255,255,0.10)` | `rgba(0,0,0,0.07)` | Button pressed |
| `--seam` | `rgba(255,255,255,0.08)` | `rgba(0,0,0,0.08)` | The one divider under the input, code block border |
| `--paper` | `#ECECEF` | `#1C1C21` | Answer text |
| `--graphite` | `#9B9BA4` | `#5F5F69` | Question text, status, icons, placeholder |
| `--error` | `#FF8A80` | `#C42B1C` | Inline error text |
| `--accent` | Windows accent colour (light variant) | Windows accent colour (dark variant) | Links, caret, focus ring, searching dot |

- `--accent` is read from Windows in Rust and passed to the window. Fallback: `#4CC2FF` dark, `#005FB8` light.
- Light/dark follows `prefers-color-scheme` (system theme).
- If acrylic is unavailable, `--glass` becomes fully opaque: `#202024` dark, `#F3F3F6` light.

### Type

One family: **Segoe UI Variable** (`"Segoe UI Variable Text", "Segoe UI", system-ui, sans-serif`). Code: `"Cascadia Mono", Consolas, monospace`.

| Token | Size / line height | Weight | Use |
|---|---|---|---|
| `--text-input` | 15px / 22px | 400 | Input text and placeholder |
| `--text-body` | 14px / 22px | 400 | Answer body |
| `--text-heading` | 15px / 22px | 600 | Headings inside answers (h1 to h3 all use this) |
| `--text-meta` | 12.5px / 18px | 400 | Question line, status line, tooltips |
| `--text-code` | 12.5px / 19px | 400 | Inline and block code |

No uppercase labels. Sentence case everywhere.

### Spacing (4px base)

`--space-1` 4px, `--space-2` 8px, `--space-3` 12px, `--space-4` 16px, `--space-5` 20px, `--space-6` 24px.

- Window inner padding: 16px horizontal.
- Input bar height: 56px total window height when compact.
- Between question line and its answer: 4px. Between one answer and the next question: 20px.
- Paragraph spacing in answers: 10px. List indent: 18px.

### Shape

| Token | Value | Use |
|---|---|---|
| `--radius-window` | 8px | Window (matches Windows 11 flyouts) |
| `--radius-control` | 6px | Icon buttons, code blocks |
| `--radius-small` | 4px | Inline code |

Shadow: rely on the native window shadow. No CSS shadows inside the window.

### Motion

| Token | Value | Use |
|---|---|---|
| Open | spring, stiffness 420, damping 32; from scale 0.96, opacity 0, y -6; origin top right | Popup shows |
| Close | 120ms, `cubic-bezier(0.16,1,0.3,1)`, opacity to 0 | Popup hides (then window hides); conversation fades on New chat |
| Height | spring, stiffness 300, damping 34 | Window grows/shrinks with content |
| Enter | 160ms, `cubic-bezier(0.16,1,0.3,1)`, opacity 0 to 1, y 6px to 0 | New question + answer block |
| Press | 100ms, scale 0.96 | Icon buttons |
| Icon swap | 150ms crossfade | Copy icon to check icon |

Streaming text is not animated. Reduced motion: no scale or translate anywhere; opacity-only transitions at 100ms; height changes snap.

## Window

- Width 420px fixed. Height follows content: 56px compact, up to 480px, then the answer area scrolls.
- Top edge and right edge stay anchored (16px from top-right of work area); it grows downward only.
- Frameless, transparent, acrylic backdrop with `--glass` tint, 8px corners, native shadow.
- New chat returns to compact height.

## Layout

Compact (idle, no messages): a single 56px bar with search icon, input ("Ask anything"), Settings icon, New chat icon.

Expanded: the same input bar on top (placeholder "Ask a follow-up"), one `--seam` line under it, then the conversation: each question as a muted line, its answer below, copy button at the answer's bottom-right on hover, and the status line ("Searching for ...") while searching.

Everything left-aligned. Newest at the bottom; auto-scroll to bottom while streaming unless the user has scrolled up.

## Components

### Input bar
- Search icon (lucide `Search`, 16px, `--graphite`), text input, then icon buttons: Settings, New chat.
- No visible box: the bar is the top of the window. Caret colour `--accent`.
- Enter sends. Esc hides the popup. Disabled while an answer streams (placeholder stays, opacity 0.6).

### Icon button
- 28px square hit area, 16px icon, `--graphite`. Hover: `--haze` fill. Pressed: `--haze-strong` + Press motion.
- Tooltip (shadcn Tooltip) after 500ms, `--text-meta`.
- Focus: 2px `--accent` ring, 2px offset.

### Question line
- The user's question, `--text-meta`, `--graphite`, max 2 lines then ellipsis.

### Answer
- Markdown via react-markdown + remark-gfm, styled with tokens only.
- Links: `--accent`, underline, open in default browser (existing behaviour).
- Code block: `--haze` fill, `--seam` 1px border, `--radius-control`, 12px padding, horizontal scroll, copy button top-right on hover.
- Tables: `--seam` row lines, no outer border, `--text-meta` header in `--graphite`.
- Copy answer button bottom-right of the answer, visible on hover or keyboard focus.

### Status line (searching)
- 6px `--accent` dot with a gentle opacity pulse (1.2s; static under reduced motion) + text using React Bits Shiny Text in `--graphite`.
- Replaced by the answer when text starts.

### Error line
- `--text-body`, `--error`, inline where the answer would be. No icon, no box.

## Copy

| Element | Copy |
|---|---|
| Input placeholder, empty | Ask anything |
| Input placeholder, after first answer | Ask a follow-up |
| Searching | Searching for "{query}" |
| Copy answer, tooltip / after click | Copy answer / Copied |
| Copy code, tooltip / after click | Copy code / Copied |
| New chat tooltip | New chat |
| Settings tooltip | Settings |
| No API key | Add your DeepSeek API key in Settings to start asking. |
| Request failed (no detail) | Couldn't get an answer. Check your connection and try again. |
| Request failed (provider message) | Couldn't get an answer: {message} |

Rules: sentence case, no exclamation marks, no apologies, errors say what happened and what to do.

## Accessibility

- Text contrast at least 4.5:1 against `--glass` over both a white and a black wallpaper. If it fails, raise the tint opacity, never lower text contrast.
- Full keyboard use: Tab order is input, Settings, New chat, then answer copy buttons.
- Visible focus ring on every interactive element.
- Icon buttons have `aria-label` matching their tooltip.
- Answer area is an `aria-live="polite"` region; status line announces "Searching for {query}".

## Don't

- Chat bubbles, avatars, cards, gradients, glow, background effects.
- Accent on anything not listed in Principles.
- New colours, sizes, or durations outside the tokens.
- Uppercase labels, emoji in UI, "→" on buttons.
- Animating streamed text or using ambient animation.
