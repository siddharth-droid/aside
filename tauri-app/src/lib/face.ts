export const MOODS = ["neutral", "happy", "amused", "curious", "unsure", "concerned", "annoyed"] as const;
export type Mood = (typeof MOODS)[number];

export type Expression =
  | Mood
  | "waking"
  | "attentive"
  | "listening"
  | "thinking"
  | "searching"
  | "pleased"
  | "sleepy"
  | "surprised"
  | "wince";

export const isMood = (value: unknown): value is Mood => MOODS.includes(value as Mood);

/**
 * The popup's expressions mapped onto the Aside orb's five moods (docs/mascot.md).
 * The negative ones (unsure, concerned, annoyed, the error wince) share the concerned mood;
 * the Island's shake still carries an error.
 */
export const ORB_MOOD = {
  neutral: "idle",
  waking: "idle",
  attentive: "idle",
  sleepy: "idle",
  listening: "curious",
  thinking: "thinking",
  searching: "thinking",
  happy: "happy",
  pleased: "happy",
  amused: "happy",
  curious: "curious",
  surprised: "curious",
  unsure: "concerned",
  concerned: "concerned",
  annoyed: "concerned",
  wince: "concerned",
} as const satisfies Record<Expression, "idle" | "happy" | "curious" | "thinking" | "concerned" | "screenshot">;
