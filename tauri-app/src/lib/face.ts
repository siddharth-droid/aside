export const MOODS = ["neutral", "happy", "amused", "curious", "unsure", "concerned", "annoyed"] as const;
export type Mood = (typeof MOODS)[number];

export type Expression =
  | Mood
  | "waking"
  | "attentive"
  | "thinking"
  | "searching"
  | "pleased"
  | "sleepy"
  | "surprised"
  | "wince";

/**
 * One eye pose, in the presence's −14..14 viewBox. Both eyes share it; `tilt` is mirrored.
 * open: lid height as a share of the full eye. arc: 1 draws a happy "^" instead of the oval.
 * lid: how far the flat top lid has come down (0–1). wince: 1 draws "> <".
 */
export type Pose = {
  open: number;
  arc: number;
  wince: number;
  lid: number;
  tilt: number;
  scale: number;
  gx: number;
  gy: number;
};

const BASE: Pose = { open: 1, arc: 0, wince: 0, lid: 0, tilt: 0, scale: 1, gx: -0.4, gy: -0.6 };
const pose = (p: Partial<Pose>): Pose => ({ ...BASE, ...p });

export const POSES: Record<Expression, Pose> = {
  neutral: BASE,
  waking: pose({ open: 0.12, gy: 0 }),
  attentive: pose({ gx: 0.7, gy: 0.1 }),
  thinking: BASE,
  searching: pose({ gy: -0.2 }),
  happy: pose({ arc: 1, gx: 0, gy: 0 }),
  pleased: pose({ arc: 1, gx: 0, gy: 0, scale: 0.92 }),
  amused: pose({ arc: 1, tilt: 10, gx: 0.2, gy: 0 }),
  curious: pose({ scale: 1.14, gx: 0.3, gy: -0.3 }),
  unsure: pose({ lid: 0.25, tilt: -8, gx: -0.7, gy: 0.2 }),
  concerned: pose({ tilt: -16, scale: 0.94, gx: 0, gy: 0.3 }),
  annoyed: pose({ lid: 0.45, tilt: 14, gx: 0, gy: 0 }),
  sleepy: pose({ lid: 0.62, gx: 0, gy: 0.5 }),
  surprised: pose({ scale: 1.28, gx: 0, gy: 0 }),
  wince: pose({ wince: 1, gx: 0, gy: 0 }),
};

/** A short body motion played once when the expression changes to this one. */
export type Reaction = "bounce" | "nod" | "tilt" | "droop" | "pop" | "shiver";

export const REACTIONS: Partial<Record<Expression, Reaction>> = {
  happy: "bounce",
  pleased: "nod",
  amused: "bounce",
  curious: "tilt",
  unsure: "tilt",
  concerned: "droop",
  annoyed: "shiver",
  sleepy: "droop",
  surprised: "pop",
};

/** Orb colours per expression; neutral states keep ORB-06's own state colours. */
export const ORB_COLORS: Partial<Record<Expression, { tint: string; sheen: string }>> = {
  happy: { tint: "#ffe08a", sheen: "#ffb84d" },
  pleased: { tint: "#ffe08a", sheen: "#ffb84d" },
  amused: { tint: "#ffc2e0", sheen: "#ff7ab8" },
  curious: { tint: "#9ff5e6", sheen: "#3fd0c9" },
  unsure: { tint: "#d9d2f0", sheen: "#a59bd6" },
  concerned: { tint: "#b9d4ff", sheen: "#6d8fd8" },
  annoyed: { tint: "#ffb0a0", sheen: "#ff5a3c" },
  wince: { tint: "#ffb0a0", sheen: "#ff5a3c" },
  sleepy: { tint: "#8a93b8", sheen: "#4c5480" },
  surprised: { tint: "#ffffff", sheen: "#ffe8a0" },
};

export const isMood = (value: unknown): value is Mood => MOODS.includes(value as Mood);

/**
 * The popup's expressions mapped onto the Aside orb's five moods (docs/mascot.md).
 * The negative ones have no mood of their own yet: they rest at idle, and the
 * Island's shake carries the error.
 */
export const ORB_MOOD = {
  neutral: "idle",
  waking: "idle",
  attentive: "idle",
  sleepy: "idle",
  thinking: "thinking",
  searching: "thinking",
  happy: "happy",
  pleased: "happy",
  amused: "happy",
  curious: "curious",
  surprised: "curious",
  unsure: "idle",
  concerned: "idle",
  annoyed: "idle",
  wince: "idle",
} as const satisfies Record<Expression, "idle" | "happy" | "curious" | "thinking" | "screenshot">;
