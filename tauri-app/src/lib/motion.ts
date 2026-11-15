// Motion tokens (docs/design.md). Durations are in seconds, as Motion expects.
import type { Transition } from "motion/react";

export const open: Transition = { type: "spring", stiffness: 420, damping: 32 };
export const openFrom = { scale: 0.96, opacity: 0, y: -6 };

// Exits use the enter curve too: ease-in would hold the panel still for the first frames.
export const close: Transition = { duration: 0.12, ease: [0.16, 1, 0.3, 1] };
/** How long the window waits for the close animation before it hides, in ms. */
export const closeMs = 120;

export const height = { stiffness: 300, damping: 34 };

export const enter: Transition = { duration: 0.16, ease: [0.16, 1, 0.3, 1] };
export const enterFrom = { opacity: 0, y: 6 };

export const press: Transition = { duration: 0.1 };
export const pressScale = 0.96;

export const iconSwap: Transition = { duration: 0.15 };

/** Searching dot: gentle opacity pulse. */
export const pulse: Transition = { duration: 1.2, repeat: Infinity, ease: "easeInOut" };

/** Reduced motion: no scale or translate, opacity-only at 100ms. */
export const reduced: Transition = { duration: 0.1 };
