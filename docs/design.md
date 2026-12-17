# Design spec: Aside popup ("Island")

Follow this file for all UI work. If something here conflicts with a request, ask before changing it. Settings and the first-run Welcome window follow the "Settings and Welcome" section below.

This file is the source of truth for values. It started from the Island v2 playground (since removed); where it differed from the playground, the difference was deliberate and is marked **(changed)**.

## Purpose

A quick-answer popup summoned over whatever the user is doing. They ask, read, and dismiss. It should feel like one physical object: a drop that becomes the input, thinks as an orb, opens into the answer, and folds back into the orb when it leaves.

## Principles

1. **One shape, many states.** Drop, orb, pill and panel are the same shape changing size. Nothing else appears or disappears around it.
2. **The shape shows state, the face shows feeling. (changed)** The presence is the Aside orb (`docs/mascot.md`). Its mood says what it is doing (thinking, searching) and how it feels about the answer (a mood the model picks). Done is happy; error is one shake of the shape. **(changed)** The orb is the one place glow and colour light are allowed; nothing else glows.
3. **Two looks, one motion.** The look follows the Windows app mode (Ink in dark, Paper in light). The motion is the same in both.
4. **Readable first.** The answer leads with a bold headline, then calm body text, code and lists. Text never re-wraps while the shape moves.
5. **Motion answers state.** Nothing moves without a reason. Reduced motion gets fades only. Nothing animates while hidden.

## Stack

Tailwind CSS v4, Motion (`motion/react`, LazyMotion + `domAnimation`), lucide-react icons, react-markdown + remark-gfm. Fonts: Geist via `@fontsource-variable/geist` (bundled, never fetched); Georgia and Cascadia Mono from Windows. No other UI or animation libraries. Exception, mascot only: React Three Fiber (`@react-three/fiber`, on the existing `three`) for the Aside orb, specified in `docs/mascot.md`. It replaced the shader orb (ORB-06) as the popup's face on 21 Nov 2026.

## Looks and theme

- **Ink** in dark app mode, **Paper** in light app mode (`prefers-color-scheme`, which WebView2 takes from the Windows app mode).
- A mode change switches the look live: colours and shadows cross-fade over 200ms (`ease`); geometry and state do not change.
- The mode comes from the window's theme (Tauri's `theme()` and theme-changed event, which Windows reports from the app mode setting), with `prefers-color-scheme` as the fallback before it is known.
- Each look is a token set. Components use tokens only; never hardcode colours, sizes or durations.

### Colour

| Token | Ink (dark) | Paper (light) | Use |
|---|---|---|---|
| `--surface` | `#111111` with a subtle top sheen `linear-gradient(180deg, rgba(255,255,255,0.03), transparent 64px)` | `#f7f6f3` | The shape's body |
| `--sheet` | none | none (single unified surface separated by a 1px `--line`) | Answer area |
| `--title` | `#f4f4f2` | `#111111` | Headline, input text |
| `--ink` | `#d4d4d1` | `#2b2b2b` | Answer body |
| `--muted` | `#858582` | `#767572` | Question line, placeholder, list markers, selection excerpt |
| `--danger` | `#e56b55` | `#b43c20` | Error text |
| `--danger-mark` | `#e56b55` | `#b43c20` | Unused since the error mark became a wince |
| `--bar` | `#f4f4f2` | `#111111` | Unused since the face moved onto the orb |
| `--caret` | `#f4f4f2` | `#111111` | Caret (monochrome, zero blue) |
| `--link` | `#f4f4f2` | `#111111` | Links (monochrome, underlined) |
| `--code-bg` | `rgba(255,255,255,0.045)` + inset 1px `rgba(255,255,255,0.07)` | `rgba(17,17,17,0.04)` + inset 1px `rgba(17,17,17,0.06)` | Code blocks |
| `--fill` | `rgba(255,255,255,0.055)` | `rgba(17,17,17,0.045)` | Icon button hover, inline code |
| `--fill-strong` | `rgba(255,255,255,0.10)` | `rgba(17,17,17,0.09)` | Icon button pressed |

### Edge and shadow **(changed: stronger, and sized to fit the window)**

So the shape stands out over any desktop, light or dark:

| Layer | Ink | Paper |
|---|---|---|
| Inner edge | inset 0 0 0 1px `rgba(255,255,255,0.12)` (was 0.07) and inset 0 1px 0 `rgba(255,255,255,0.10)` | inset 0 0 0 1px `rgba(255,255,255,0.7)` |
| Outer ring | 0 0 0 1px `rgba(0,0,0,0.55)` | 0 0 0 1px `rgba(0,0,0,0.10)` (was an inset 0.05) |
| Contact shadow | 0 2px 6px -1px `rgba(0,0,0,0.45)` | 0 2px 6px -1px `rgba(0,0,0,0.12)` |
| Depth shadow | 0 16px 32px -16px `rgba(0,0,0,0.65)` | 0 16px 32px -16px `rgba(0,0,0,0.30)` |
| Motion edge (only while the shape moves; fades out 200ms after it stops) | 0 0 0 1px `rgba(255,255,255,0.18)` and 0 0 12px `rgba(255,255,255,0.10)` | 0 0 0 1px `rgba(0,0,0,0.18)` and 0 0 12px `rgba(0,0,0,0.10)` |

The depth shadow's reach is 0px above, 16px to the sides and 32px below the shape; the motion glow reaches 12px all round. That sets the window's gutter (see Window).

### Type

| Token | Size / line height | Weight | Font | Use |
|---|---|---|---|---|
| `--text-input` | 15 / 22 | 400 | Geist | Input text, placeholder |
| `--text-headline` (Ink) | 19 / 26, −0.005em | **700 (changed from 400)** | Georgia | First sentence of an answer |
| `--text-headline` (Paper) | 17 / 24, −0.01em | **700 (changed from 600, 16.5/23)** | Geist | First sentence of an answer |
| `--text-body` | 14 / 22 | 400 | Geist | Answer body, list items, error text |
| `--text-heading` | 15 / 22 | 600 | Geist | Markdown headings inside an answer |
| `--text-meta` | 12.5 / 18 | 400 | Geist | Question line, status caption, button hints |
| `--text-note` | 12 / 16 | 400 | Geist | Paper's done note |
| `--text-code` | 12.5 / 19 | 400 | Cascadia Mono, Consolas | Inline and block code |

The headline is at least two weight steps above the body in both looks. Sentence case everywhere; no uppercase labels.

## Geometry

| Token | Value | Use |
|---|---|---|
| `--panel-width` | 420px | Pill and panel width |
| `--bar` | 56px | Pill height and the bar at the top of the panel |
| `--panel-max` | 480px | Panel max height; then the answer area scrolls |
| `--orb` | **64px (changed from 56)** | The thinking orb |
| `--drop` | 12px | The drop's starting size |
| `--presence` | 28px in the bar, **32px in the orb (changed)** | The Aside orb |
| `--radius-panel` | Ink 24px, Paper 20px | Panel corners |
| `--radius-code` | 10px | Code blocks |
| `--radius-sheet` | 14px | Paper's sheet |
| `--icon-button` | 30px round, 16px icon | Settings, New chat, copy |

**Corner radius** is derived from the size, never animated on its own: while the height is ≤ 56px the radius is `min(width, height) / 2` (drop, orb and pill are fully round); above that it goes from 28px to the look's panel radius over the next 64px of height: `28 + (panel − 28) × min(1, (height − 56) / 64)`.

**Anchoring.** The shape is anchored at its top-right corner, 16px from the top-right of the work area. Width grows to the left, height grows down.

**Content layout.** The answer is laid out once at the full 420px width, pinned to the shape's right edge, inside a clip. The morph only reveals it; it never re-wraps mid-motion. Ink content padding 2px 22px 22px; Paper content padding 0 6px 6px with the sheet (padding 14px 16px 16px) inside.

**Bar layout (changed, 21 Nov 2026).** The orb sits outside the bar now (see Presence), so the input text runs from 20px to the icon buttons: Capture, Settings and New chat, at the right. Bar contents fade with width: opacity 0 at a width of 100px, 1 at 180px.

## Window **(changed)**

- Transparent, frameless, no native shadow, no window rounding, click-through everywhere except over the shape (the existing cursor tracker).
- **Size 452 × 536** (was 452 × 512): 16px gutter top, left and right, **40px at the bottom**. The new depth shadow reaches 32px below the shape; at 480px panel height it would be clipped by a 16px gutter. Sides fit (16px reach) and the top fits (0px reach). The motion glow (12px) fits everywhere.
- The drop happens inside this window (see Arriving); no part of it needs more room.
- **Placement:** on show, the window goes to the top-right of the work area of **the monitor under the cursor** (was always the primary monitor): window right edge on the work area's right edge, window top on the work area's top, so the shape's corner is 16px in.
- The panel rect reported for click-through is the shape's current bounds, including the 64px orb.

## States

| State | Shape | Bar | Presence | Content |
|---|---|---|---|---|
| hidden | none (window hidden) | – | – | – |
| arriving | drop → 64px orb → 420 × 56 pill | fades in with width | face waking (lids low) | hidden |
| idle | 420 × 56 pill | caret + "Ask anything" (or "Ask a follow-up" after an answer) | face neutral, glancing; sleepy after 25s untouched | hidden |
| typing | pill | typed text + caret | face attentive (looks at the text); orb surges on each typed character | hidden |
| thinking (first question) | 64px orb, breathing | hidden (width) | face thinking (gaze drifts up-left); orb in its thinking state | hidden |
| thinking (follow-up, panel already open) **(decided)** | stays the panel | "Ask a follow-up", disabled | face thinking in the bar's 28px presence | conversation stays; new question line appears |
| searching (a thinking sub-state) **(decided)** | orb (or panel on a follow-up) | as thinking | face searching (eyes sweep left–right) | caption "Searching for "{query}"" in `--text-meta` `--muted`, right-aligned under the orb, one line, max 260px with ellipsis; on a follow-up it is the status line under the new question |
| streaming | panel, height follows content up to 480px | "Ask a follow-up", input disabled | face shows the reply's mood; orb speaking, tinted by the mood, surging on each token | answer arrives word by word |
| done | panel | "Ask a follow-up", input enabled | the reply's mood, or pleased (happy arcs, a nod) if it was neutral | full answer; Paper adds the done note |
| error | panel | "Ask a follow-up" | wince (> <) for 1.1s, then concerned | error text where the answer would be |
| closing | panel/pill → 64px orb → evaporates | fades | orb shrinks and fades | fades |

The shape opens into the panel when the first token, search status or error of the *first* question arrives; until then a first question waits in the orb.

## Motion

All values are Motion springs or tweens. One set for both looks **(changed: Paper's tweens are dropped)**.

| Token | Value | Use |
|---|---|---|
| `pill` | spring stiffness 260, damping 24, mass 1 | Every width and height change |
| `soft` | spring stiffness 260, damping 26 | Squash release |
| `snappy` | spring stiffness 420, damping 30 | Closing back into the orb (Liquid Voice's snappy spring) |
| `ease` | `cubic-bezier(0.22, 1, 0.36, 1)` | Fades, the drop, word arrival, tick |
| `breathe` | 1.6s per half cycle, `cubic-bezier(0.37, 0, 0.63, 1)`, mirrored, infinite | Orb scale while thinking |

### Jelly

While the width moves, the shape trades height for width: `squash = clamp(widthVelocity / 5200, −0.14, 0.14)`; drawn width = width × (1 + squash × 0.25); drawn height = height × (1 − squash).

### Arriving **(changed: a short drop in the corner, no flight from the cursor)**

1. 0–320ms (`ease`): a 12px drop appears with its centre 26px above the orb's resting centre (its top 16px below the window top) and grows to the 64px orb while falling into place.
2. 320–420ms: the orb rests. The motion edge is on during 1–2.
3. From 420ms: width springs 64 → 420 and height 64 → 56 (`pill`, with jelly). The bar fades in with width.
4. The state becomes idle at 1150ms.

The input is focused at the start of arriving so typing can begin at once.

### Thinking

- Size: width and height spring to 64 (`pill`).
- Breathing: scale 1 ↔ 1.06 (`breathe`) **plus (changed) the inner edge's opacity 0.12 ↔ 0.20 on the same cycle**, so the orb looks alive without moving more.

### Streaming

- Width 420; height = min(56 + content height, 480) (`pill`), retargeting as content grows.
- Ink only: while streaming, the answer area's bottom 26px fades out (mask `linear-gradient(to bottom, #000 calc(100% − 26px), transparent)`).
- Content fades in over 180ms (`ease`), 120ms after the panel starts opening.

### Word arrival (both looks)

Each word (or token) mounts once: opacity 0 → 1 and blur 4px → 0 over 220ms (`ease`). Words are inline-blocks that keep their trailing space so text never reflows. Paper's 45ms list-row stagger is dropped **(changed)**.

### Presence: the Aside orb **(changed: replaces the shader orb and its face, 21 Nov 2026)**

Code: `src/components/popup/Presence.tsx`, using `src/components/mascot` (spec: `docs/mascot.md`).

- Rendered at 32px and scaled with the presence slot (8px drop → 32px orb → 28px bar), so the canvas never resizes mid-animation. It follows the look (Paper/Ink).
- It stays mounted so the shader compiles at startup, not on the first summon. It stops rendering while the window is hidden.
- **Moods (picked by the model):** the reply starts with a hidden `[mood:x]` tag. Rust strips it from the stream and the stored history (`src-tauri/src/ai/mood.rs`) and emits `ai-mood`.
- The popup's expressions (`src/lib/face.ts`, priority as before: surprised, waking, thinking/searching, streaming mood, sleepy, attentive, error, done mood, neutral) map onto the orb's moods:

| Expression | Orb mood |
|---|---|
| neutral, waking, attentive, sleepy | idle (eyes drift toward the cursor, occasional blink) |
| thinking, searching | thinking |
| happy, pleased, amused | happy |
| curious, surprised | curious |
| unsure, concerned, annoyed, wince | idle for now: the orb has no negative mood yet; the shape's shake carries the error |

### Context, auto-infer and capture **(updated, 25 Nov 2026)**

Code: `src/components/popup/Context.tsx`, `src/Capture.tsx`, `src-tauri/src/selection.rs`, `src-tauri/src/capture.rs`.

- **Context preview:** when the user summons with text selected, or after a capture, the panel shows a single quiet 2-line muted excerpt (no vertical left quote bar, no card chrome, no action chips) or thumbnail below a 1px `--line`, with an × to drop it. The placeholder becomes "Press Enter, or ask anything".
- **Auto-infer:** pressing Enter with nothing typed lets Aside infer the most helpful response (translate foreign text, explain/fix code or errors, clarify rough writing, or explain briefly). Typing overrides inference directly.
- **Answer actions:** under the latest finished answer: quiet inline `Replace` (`Ctrl ↵`, when the question came from a selection) and `Copy` (`Ctrl ⇧ C`). Replace pastes into the user's app and closes the panel.
- **Capture:** dragging the orb more than 8px, or the bar's Capture button, opens a full-screen overlay: a 24% dim, a crosshair, and the hint "Drag over what you want to ask about · Esc to cancel" in a dark pill at the top. While drawing, the box is clear (everything else stays dimmed) and framed by the screenshot brackets from `docs/mascot.md` (3px). Esc, a click, or a box under 8px cancels.

### Show me **(new, 23 Nov 2026; follow-along added 29 Nov 2026; PRODUCT.md v2 & v5)**

Code: `src/Points.tsx`, `src-tauri/src/points.rs`, `src-tauri/src/capture.rs`, the `[point: …]` and `[guide: …]` tags in `src-tauri/src/ai/mood.rs`.

- After a capture, the vision model marks each visible step's target with a hidden `[point: x1 y1 x2 y2 | label]` tag: a box on a 0-1000 scale relative to the capture (Qwen3-VL's native grounding), at most 5, only for things visible in it. Boxes outside the scale, empty, or covering more than 60% of the capture are dropped. When more steps remain after clicking (such as inside a menu or dialog yet to open), the reply ends with `[guide: next]`; otherwise `[guide: done]`.
- They light up on the real screen in a full-screen overlay that is always click-through and never takes focus. The current step gets the spark-and-halo from `docs/mascot.md` and a dark pill label under it (above it near the bottom of the screen): a numbered amber dot when there are several steps, then the label (plus `· Esc to stop` in follow-along mode). Later steps wait as faint numbered outlines; finished ones fade.
- Clicking inside the current step (within 8px, on mouse release) moves on. When `[guide: next]` is active and the user clicks the last visible step, the halo hides immediately, Aside waits for the UI inside the user's captured box to settle, re-captures only that box, and streams the next step (speaking it aloud when Read answers aloud is enabled).
- The panel stays open while points or follow-along guidance are active, showing a step bar under the answer (`Guiding · click the lit item · Esc to stop` or `Step 2 of 3 · click the lit item`), with Back (Ctrl ↑), Next (Ctrl ↓) and Stop (Esc) actions.
- Pressing Esc in any app while Show me is active stops guidance at once without closing the user's open menu or dialog. Points also clear on a new question, New chat, or when the panel closes.

### Settings and Welcome **(new, 24 Nov 2026; PRODUCT.md v3)**

Code: `src/Settings.tsx`, `src/Welcome.tsx`, `src/components/settings/`.

- Same tokens and looks as the panel (Paper/Ink, following the Windows app mode). The window background is `--surface`.
- **Settings** is one scrolling page of sections, max 560px wide, 20px padding, 22px between sections: Shortcut, Answers (model, keys, translate-to), Screen captures, Memory, What is sent where.
- **Section:** a title in `--muted` 12.5px/500, then a card (`--raised`, 12px radius, a 1px `--line` ring) of rows, then an optional hint in `--muted` 12px.
- **Row:** min 48px tall, 9px 14px padding, label in `--title` 13.5px with an optional detail line in `--muted` 12px; controls at the right, or below for fields (stacked). Rows are split by 1px `--line` hairlines.
- **Controls:** buttons 30px tall, 8px radius, `--fill` (hover `--fill-strong`); one primary per row at most, `--title` on `--surface`. Fields 30px, `--fill`, a 2px `--caret` focus ring. Switch 38×22 in `--caret` when on. Segmented control for 2 to 3 options (replaces the UI SDK select). Shortcuts show as `kbd` chips.
- **Keys:** saved keys say "Saved in Windows Credential Manager" with Replace and Remove; missing keys show a password field, Save, and "Get a key" (opens the provider's page).
- **Welcome** (first run only): the orb (88px) at the top, then five short steps: Meet Aside ("Keep working. Ask Aside."), Shortcut, Key (skippable), What is sent where, Try it (a sample sentence to select and translate). Step dots at the bottom left; Back and the primary Continue/Done at the right.

### Error

The shape shakes once: x 0, −3, 3, −2, 2, 0 over 360ms. Error text in `--danger`.

### Closing (Esc, trigger, clicking elsewhere) **(changed: 400ms in total, was 760ms)**

1. 0–100ms: content and bar fade (`ease`); the orb scales to 0.4 and fades over 100ms (`ease`).
2. From 30ms: height and width spring to the 64px orb (`snappy`).
3. 250–400ms: the orb scales to 0.6 and fades out over 150ms (`ease`, an ease-out) **(changed from ease-in)**.
4. At 400ms the window hides and all animation stops.

**Interrupt:** a trigger press during closing cancels it and reopens at once: the hide is cancelled, the window is focused, opacity and scale return to 1 and the shape springs (`pill`) back to what it was before closing (the panel if there is a conversation, otherwise the pill), with the input focused. No drop is replayed.

New chat keeps the popup open (it never closes it): content fades, and the panel springs back to the 420 × 56 pill.

## Reduced motion

- No drop, no springs, no jelly, no shake, no breathing, no gaze drift, no blink.
- Arriving: the pill fades in over 120ms. Closing: fades out over 120ms, then hides.
- Size changes jump. Words fade in over 100ms (linear). The orb holds still (no breathing, swirl or bob).
- Expressions still change, but instantly: no springs, blinks, glances, gaze drift or body reactions.

## Components

- **Icon button:** 30px round, 16px lucide icon, `--muted`; hover `--fill` and `--title`; pressed `--fill-strong` and scale 0.96 (100ms); focus 2px `--caret` ring, 2px offset.
- **Button hint (changed, 23 Nov 2026: replaces floating tooltips):** the bar's icon buttons name themselves in plain text inside the bar, 8px left of the button row, `--text-meta` `--muted`, fading in and out over `--duration-fade`. The input fades out underneath it (a mask) so the two never overlap. The first hint waits 500ms of hover; within 300ms of one closing, the next shows at once (no delay, no fade-in). Keyboard focus shows it at once. A click, pointer leave, blur, the window losing focus or the panel leaving open state clears it. Floating tooltips are not used: they appear outside the one shape and can outlive it. Buttons in the answer area show no hint; their copy feedback is inline ("Copied" beside the button for 1.5s).
- **Question line:** `--text-meta`, `--muted`, at most two lines, then an ellipsis.
- **Headline:** the first sentence of the first paragraph (up to the first `.`, `!` or `?` followed by a space or the end). If the answer starts with code, a list or a heading, there is no headline. While streaming, an unfinished first sentence is already shown as the headline (so words never jump from body to headline); if it grows past 160 characters without ending, it becomes body text instead.
- **Body:** paragraphs 10px apart; lists indented 16px with 4px `--muted` dots; markdown headings use `--text-heading`; links `--link`, underlined.
- **Code block:** `--code-bg`, `--radius-code`, padding 10px 12px, horizontal scroll, copy button top-right on hover or focus.
- **Copy answer:** bottom-right of an answer, on hover or keyboard focus, once complete.
- **Overflow:** past 480px the answer area scrolls with the overlay scroll thumb already in the app (hidden native scrollbar, thin thumb on hover or scroll), locked while the height animates.
- **Paper done note:** "Answered · ready for a follow-up" in `--text-note`, `--muted`, 12px above the end of the sheet.

## Copy

| Element | Copy |
|---|---|
| Input placeholder, empty | Ask anything |
| Input placeholder, after first answer | Ask a follow-up |
| Searching caption | Searching for "{query}" |
| Thinking (screen readers only) | Thinking |
| Done note (Paper) | Answered · ready for a follow-up |
| Copy answer, label / after click | Copy answer / Copied |
| Copy code, label / after click | Copy code / Copied |
| Capture hint | Capture part of the screen |
| New chat hint | New chat |
| Settings hint | Settings |
| No API key | Add your DeepSeek API key in Settings to start asking. |
| Request failed (no detail) | Couldn't get an answer. Check your connection and try again. |
| Request failed (provider message) | Couldn't get an answer: {message} |

Rules: sentence case, no exclamation marks, no apologies, errors say what happened and what to do.

## Accessibility

- Text contrast at least 4.5:1 on its surface in both looks. Computed: Ink muted 5.1:1, body 11.9:1, danger 5.6:1, link 10.0:1; Paper muted 5.1:1 on the sheet and 4.8:1 on the surface, danger 5.0:1, link 5.8:1. Paper's danger, link, placeholder and note colours were darkened from the playground (3.3, 4.2, 3.2 and 2.8:1) to meet this.
- Full keyboard use: Tab order is input, Settings, New chat, then copy buttons; visible focus on every control.
- Icon buttons have an `aria-label` matching their hint; "Copied" is announced (`role="status"`).
- The answer area is `aria-live="polite"`; "Thinking" and the searching caption are `role="status"`.
- The presence (the orb) is `aria-hidden`; every state it shows is also stated in text or to screen readers.

## Don't

- Glow, gradient light, edge rings of colour, purple-blue gradients, `backdrop-filter` (the orb excepted).
- Chat bubbles, avatars, cards, badges, sparkle icons, emoji.
- A second shape, or anything that appears outside the one shape (except the searching caption).
- New colours, sizes or durations outside the tokens.
- Animating while hidden; motion without a state behind it.

## Credits

The motion language (the springs, the `[0.22, 1, 0.36, 1]` ease, the jelly, the centre-weighted waveform, bars gathering on close, the drawn tick) and both palettes come from Pin UI's Liquid Voice, Reader Card and Search Card components (https://www.pinui.xyz, https://github.com/shadcn-labs/Pin-UI), which its README states are MIT licensed. The Pin UI name, logo and demo media are not used. The eyes come from the round 2 Face concept; the moods and event reactions were inspired by companion characters such as Grok's companions and Verity, without using either one's design. The Aside orb is original work (docs/mascot.md); the earlier shader orb (ORB-06 from shadercn) is no longer used.
