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
