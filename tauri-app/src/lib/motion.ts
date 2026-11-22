import type { Transition } from "motion/react";

export const pill: Transition = { type: "spring", stiffness: 260, damping: 24, mass: 1 };
export const soft: Transition = { type: "spring", stiffness: 260, damping: 26 };
export const snappy: Transition = { type: "spring", stiffness: 420, damping: 30 };
export const ease = [0.22, 1, 0.36, 1] as const;
export const breathe: Transition = { duration: 1.6, ease: [0.37, 0, 0.63, 1], repeat: Infinity, repeatType: "mirror" };
export const breatheScale = 1.06;

export const dropMs = 320;
export const widenAtMs = 420;
export const arriveMs = 1150;
export const closeShrinkDelay = 0.03;
export const evaporate: Transition = { duration: 0.15, delay: 0.25, ease };
export const evaporateScale = 0.6;
export const closeMs = 400;

export const jellyVelocity = 5200;
export const jellyMax = 0.14;

export const shake = { keyframes: [0, -3, 3, -2, 2, 0], transition: { duration: 0.36 } as Transition };

export const press: Transition = { duration: 0.1 };
export const pressScale = 0.96;
export const iconSwap: Transition = { duration: 0.15 };

export const reduced: Transition = { duration: 0.12 };
export const reducedMs = 120;
