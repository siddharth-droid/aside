# Mascot spec: the Aside orb

Source of truth for Aside's mascot and brand character. Follow it in all work that shows the mascot. If a request conflicts with this file, ask before changing it. Popup chrome (the panel, type, answer layout) stays in `docs/design.md`.

Reference: the five-orb lineup the user supplied on 21 Nov 2026 (idle against an edge, happy, curious, pointing, screenshot). Match it closely.

## Character

A small frosted-glass pebble with a warm light inside and two dark eyes. It lives at the right edge of the screen, peeks out, and comes forward when called. It is calm, premium and restrained, in the spirit of Apple hardware: nothing cartoonish, no bounce, no stickers, no speech bubbles stuck to it.

## Body

- **Shape:** a sphere, with the dock side (the right side) slightly flattened like a pebble, so it can sit flush against the screen edge. The flattening starts at 80% of the radius and squashes what lies beyond it to about half its depth.
- **Glass:** a soft frosted pearl. Warm grey and translucent, never crisp. It can't refract the desktop (a transparent window can't see those pixels), so it reads as glass through:
  - a frost veil over the light inside, so colours read pastel rather than candy (Paper only; Ink lets the light through brighter);
  - a soft, slightly darker glass band toward the silhouette, partly see-through (real alpha), with a faint lighter refraction ring just inside it and a pearl tint;
  - a silhouette that fades over its last few pixels: no outline, no hard rim;
  - a broad soft sheen at the upper left rather than a hot spot, and a gentle rim light (stronger in Ink).
- **Core:** a broad, cloudy volume of light that fills most of the body, brighter and paler in the middle and fading to its edge colour. Slow, soft variation drifts through it so it never looks like a perfect blob. Its colour, brightness and spread carry the mood. **Happy** floods the whole body: a bright centre, a warm ring at the edge, and light past the silhouette.
- **Aura:** every mood throws a faint glow of its core colour around the orb, stronger when happy and in Ink.
- **Shadow:** a soft, wide ellipse below the orb, about 70% of its width, very low opacity, picking up a little of the core's colour like light on a real floor. It follows the breathing.
- **No** mouth, hands, limbs, accessories, outlines or text on the body.

## Face

- Two simple oval eye-dots, dark warm brown, centred slightly above the middle and set about a third of the diameter apart. They are soft beads seen through frosted glass, not vector shapes: soft edges, slightly translucent, with a faint glossy lift at the top. Arches and closed curves are thick and rounded.
- The eyes change shape for mood (oval, arch, closed curve) and drift up to a few pixels toward what the orb is looking at (the cursor or the pointing target).
- It blinks occasionally (every 4 to 7 seconds, 150ms) when idle or curious. It never blinks while thinking.

| Token | Paper (light) | Ink (dark) |
|---|---|---|
| `eye` | `#47362f` | `#2e1f16` |

## Moods

Mood lives in the core colour and the eyes. The body, size and position never change with mood.

| Mood | Core (centre → edge) | Core brightness | Eyes | Extra |
|---|---|---|---|---|
| `idle` | `#ffd27a` → `#f5a742` warm amber | 1.0 | neutral ovals | occasional blink |
| `happy` | `#fff1c9` → `#ff9e6b` bright amber to peach | 1.25 | curved arches (︵ ︵) | core floods the whole body and glows past it |
| `curious` | `#c4f5ec` → `#4fc4bb` cool teal | 1.0 | right eye 25% larger | whole orb tilts 8° |
| `thinking` | `#f2c98a` → `#c9894a` dimmed amber | 0.6 | look up | slow swirl inside the core, one turn per 4s |
| `concerned` | `#d3ddeb` → `#7d93b8` cool blue-grey | 0.8 | look down and aside, right eye slightly smaller | leans 5°; for unsure or worrying answers and errors (added 24 Nov 2026) |
| `screenshot` | `#ffb8a8` → `#ff7f6e` soft coral | 1.1 | closed (‿ ‿) | four light corner brackets frame the capture |

## Looks

The orb follows the app's look (Paper in light app mode, Ink in dark), like the rest of the app.

- **Paper:** milky white glass (`#eef0f3` interior), warm-white rim at low strength, core as in the table.
- **Ink:** the same character in smokier, darker glass (`#2a2c33` interior), with a brighter, more saturated core (brightness × 1.35, saturation +20%) and a stronger rim light (about twice Paper's). It must never read as a flat white blob on a dark desktop.

## Pointing

No arrows. The orb sends a little of its own light to the target, and the target ends up lit.

- **Spark:** a small bright spark (white centre, glow in the core colour) leaves the side of the body facing the target and glides there along one soft arc, trailing a short tapered comet tail. The arc bows gently (below the straight line when the target is level or lower, above it when higher), and its bow is capped so long throws stay calm.
- **Halo:** when the spark arrives it melts into the target and a soft halo blooms around it:
  - It hugs the target's box with 6px of padding and 10px corners, or is a 30px soft circle when the target is only a point.
  - It has a crisp warm-white 1.5px edge, an outer glow in the core colour, and a whisper of tint inside.
- **Link:** while it holds, the halo's glow breathes with the orb (same 3s cycle), the eyes stay on it, and a few faint motes of light drift slowly along the arc from the orb to the halo.
- **Motion:**
  - Flight: 650ms, ease-in-out.
  - Bloom: 450ms, ease-out, settling from 12% larger, starting as the spark arrives. The spark and tail fade into it.
  - Motes: fade in 300ms after the bloom. Each takes 2.8s from orb to halo.
  - Release: everything fades over 260ms.
- **Reduced motion:** no spark, tail or motes. The halo fades in and out (120ms).
- `pointAt` takes a point or a box. Prefer a box (the element's bounds) so the halo can hug it.
- **Steps (show me):** with several targets, only the current one gets the spark and halo; later ones wait as faint outlines (1.5px warm white at 55%, a soft amber glow) with a small numbered dot, and a dark pill label names the current one. See `docs/design.md`, "Show me".

## Screenshot frame

- Four L-shaped corner brackets in warm white (`#fff1e4`) with a soft warm glow, 2px thick (3px on frames over 160px), arms about 13% of the frame's shorter side (16 to 32px), slightly rounded.
- They frame the region being captured. When there is no region yet (for example the moment of capture from the dock), they frame the orb itself.
- They appear over 200ms (fade, settling from 6% larger) and leave over 150ms.

## Placement

- **Docked (default):** pinned to the right edge of the screen at a remembered height, half peeking out: half the orb is past the edge, and the flattened side faces the edge.
- **Summoned:** it slides out until it is fully visible, floats 24px from the edge, and bobs very slightly (±2px over 6s).
- **Tucked:** when it has been idle for a while, it slides back to docked.
- The popup opens out of the orb (see `docs/design.md`). The orb is the popup's only face.

## Size

- 64px diameter at 100% display scale (scaled with Windows DPI). The demo also shows it large (about 200px) for comparison with the reference.

## Motion

Calm, never bouncy. No springs that overshoot, no squash and stretch, no spinning.

| What | Value |
|---|---|
| Breathing | scale 1.00 → 1.03 → 1.00, 3s loop, sine |
| Core colour and brightness | 400ms ease-in-out |
| Eye shape and look | 150ms |
| Curious tilt | 400ms ease-in-out |
| Slide out (undock) | 520ms, ease `[0.22, 1, 0.36, 1]` |
| Tuck back (dock) | 420ms, ease-in-out |
| Ribbon draw / retract | 600ms ease-out / 300ms ease-in |
| Corner brackets in / out | 200ms / 150ms |

**Reduced motion:** no breathing, bobbing or swirl. Docking, ribbon and brackets fade instead of moving or drawing. Colour and eye changes stay, because they carry meaning.

## Window

- A separate Tauri window: transparent, undecorated, always on top, no taskbar entry, covering the monitor's work area so the ribbon and brackets can reach anything on screen.
- Click-through everywhere except over the orb. Windows can only make a whole window click-through, so the Rust side polls the cursor (about 30Hz) and turns click-through off only while the cursor is over the orb's hit area, which the frontend reports.
- The 3D canvas covers only the orb. The ribbon and brackets are SVG/DOM in the overlay.

## Component

```tsx
<AsideOrb
  mood="idle" | "happy" | "curious" | "thinking" | "screenshot"
  pointAt={rect | { x, y }} // viewport px; a box for the halo to hug, or a point; omit to stop
  docked={true | false}
  capture={rect}         // optional region for the screenshot frame
  look="paper" | "ink"   // defaults to the app look
  renderer="auto" | "gl" | "lite"
  size={64}
/>
```

- **gl:** React Three Fiber. One custom shader for the body: the core is raymarched as a soft volume of light inside the sphere, wrapped in the frosted shell, band, rim, highlight and sheen described above. The eyes are a signed-distance shader on a plane just in front of the body (ovals, arches and closed curves morph into each other). A soft halo plane behind and a shadow plane below. No refraction or transmission pass: that read as grainy plastic.
- **lite:** CSS/SVG only (radial gradients, blur, inset shadows, an SVG face) for low-power mode. Same props, same moods, same motion values. Used when WebGL2 is missing, or chosen in settings.
- `auto` picks `gl` when WebGL2 is available, otherwise `lite`.

## Don't

- No mouth, limbs, hands, hats, emoji, sparkles or confetti.
- No bouncing, wobbling, spinning or flying around the screen.
- No saturated neon, gradients outside the core, or glows on anything other than the core, rim, ribbon and brackets.
- No drop shadows other than the soft one below the orb.
- Don't copy existing mascots; this character is Aside's own.
