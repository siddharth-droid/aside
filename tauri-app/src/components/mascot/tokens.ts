// Values from docs/mascot.md. Change them there first.

export type Mood = "idle" | "happy" | "curious" | "thinking" | "concerned" | "screenshot";
export type Look = "paper" | "ink";
export const MOODS: Mood[] = ["idle", "happy", "curious", "thinking", "concerned", "screenshot"];

export type Point = { x: number; y: number };
export type Rect = { x: number; y: number; width: number; height: number };

/** Eye shape weights: neutral ovals, happy arches, closed curves. */
export type EyeShape = { oval: number; arch: number; closed: number };

export type MoodSpec = {
  center: string;
  edge: string;
  brightness: number;
  eyes: EyeShape;
  /** Extra scale for the right eye (curious). */
  rightEye: number;
  /** Whole-orb tilt in degrees (curious). */
  tilt: number;
  /** Where the eyes look when nothing else holds them, -1..1. */
  gaze: Point;
  swirl: number;
  blinks: boolean;
  /** How far the core light fills the body (happy floods it). */
  spread: number;
};

const OVAL: EyeShape = { oval: 1, arch: 0, closed: 0 };

export const MOOD: Record<Mood, MoodSpec> = {
  idle: { center: "#ffd27a", edge: "#f5a742", brightness: 1, eyes: OVAL, rightEye: 1, tilt: 0, gaze: { x: 0, y: 0 }, swirl: 0, blinks: true, spread: 1 },
  happy: { center: "#fff1c9", edge: "#ff9e6b", brightness: 1.25, eyes: { oval: 0, arch: 1, closed: 0 }, rightEye: 1, tilt: 0, gaze: { x: 0, y: 0 }, swirl: 0, blinks: false, spread: 1.9 },
  curious: { center: "#c4f5ec", edge: "#4fc4bb", brightness: 1, eyes: OVAL, rightEye: 1.25, tilt: -8, gaze: { x: 0.6, y: 0.1 }, swirl: 0, blinks: true, spread: 1 },
  thinking: { center: "#f2c98a", edge: "#c9894a", brightness: 0.6, eyes: OVAL, rightEye: 1, tilt: 0, gaze: { x: 0.35, y: 1 }, swirl: 1, blinks: false, spread: 0.9 },
  concerned: { center: "#d3ddeb", edge: "#7d93b8", brightness: 0.8, eyes: OVAL, rightEye: 0.92, tilt: 5, gaze: { x: -0.25, y: -0.55 }, swirl: 0, blinks: true, spread: 0.9 },
  screenshot: { center: "#ffb8a8", edge: "#ff7f6e", brightness: 1.1, eyes: { oval: 0, arch: 0, closed: 1 }, rightEye: 1, tilt: 0, gaze: { x: 0, y: 0 }, swirl: 0, blinks: false, spread: 1.25 },
};

export const LOOK = {
  paper: { glass: "#eef0f3", tint: "#ffffff", eye: "#47362f", rim: 0.25, rimColor: "#fffaf2", coreBoost: 1, satBoost: 1, bracket: "#fff1e4" },
  ink: { glass: "#2a2c33", tint: "#c9ccd6", eye: "#2e1f16", rim: 0.8, rimColor: "#ffe9d2", coreBoost: 1.35, satBoost: 1.2, bracket: "#fff1e4" },
} as const;

export const MOTION = {
  breatheSec: 3,
  breatheAmp: 0.03,
  colorMs: 400,
  eyeMs: 150,
  tiltMs: 400,
  undockMs: 520,
  dockMs: 420,
  undockEase: [0.22, 1, 0.36, 1] as const,
  dockEase: [0.65, 0, 0.35, 1] as const,
  pointTravelMs: 650,
  pointBloomMs: 450,
  pointReleaseMs: 260,
  bracketInMs: 200,
  bracketOutMs: 150,
  swirlSec: 4,
  blinkMinMs: 4000,
  blinkMaxMs: 7000,
  bobPx: 2,
  bobSec: 6,
  floatGapPx: 24,
};

/** Fraction of the radius where the dock side starts to flatten, and how much depth past it survives. */
export const FLATTEN = { from: 0.8, keep: 0.45 };

export function prefersReducedMotion() {
  return typeof matchMedia !== "undefined" && matchMedia("(prefers-reduced-motion: reduce)").matches;
}

export function systemLook(): Look {
  return typeof matchMedia !== "undefined" && matchMedia("(prefers-color-scheme: dark)").matches ? "ink" : "paper";
}

let webgl2: boolean | undefined;
export function hasWebGL2() {
  if (webgl2 === undefined) {
    try {
      webgl2 = !!document.createElement("canvas").getContext("webgl2");
    } catch {
      webgl2 = false;
    }
  }
  return webgl2;
}
