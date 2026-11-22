import { lazy, Suspense, useCallback, useEffect, useRef, useState, type CSSProperties, type HTMLAttributes } from "react";
import { LazyMotion, domAnimation, useAnimate } from "motion/react";
import { OrbLite } from "./OrbLite";
import { Pointer, centerOf, toRect } from "./Pointer";
import { CaptureFrame } from "./CaptureFrame";
import { LOOK, MOOD, MOTION, hasWebGL2, prefersReducedMotion, systemLook, type Look, type Mood, type Point, type Rect } from "./tokens";
import "./mascot.css";

const OrbGL = lazy(() => import("./OrbGL").then((x) => ({ default: x.OrbGL })));

export type AsideOrbProps = {
  mood?: Mood;
  /** What to point at, in viewport px: a point, or a box for the halo to hug. Omit to stop pointing. */
  pointAt?: Point | Rect | null;
  /** Docked: half past the right edge of its container. Undocked: floating beside the edge. Only for placement="edge". */
  docked?: boolean;
  /** Region framed by the screenshot brackets. Defaults to the orb itself. */
  capture?: Rect | null;
  look?: Look;
  renderer?: "auto" | "gl" | "lite";
  /** Orb diameter in px. */
  size?: number;
  /** edge: pinned to the right edge of the positioned parent. inline: sits in the flow. */
  placement?: "edge" | "inline";
  /** Distance from the top of the container, for placement="edge". */
  top?: number | string;
  /** Stop rendering entirely (nothing animates while hidden). */
  paused?: boolean;
  /** Props for the orb's own box (the circle itself): click handlers, hit-area markers, labels. */
  boxProps?: HTMLAttributes<HTMLDivElement> & Record<`data-${string}`, unknown>;
  className?: string;
  style?: CSSProperties;
};

function useMedia<T>(query: string, read: () => T) {
  const [v, setV] = useState(read);
  useEffect(() => {
    const mq = matchMedia(query);
    const on = () => setV(read());
    mq.addEventListener("change", on);
    return () => mq.removeEventListener("change", on);
  }, [query]);
  return v;
}

export function AsideOrb({
  mood = "idle",
  pointAt = null,
  docked = true,
  capture = null,
  look: lookProp,
  renderer = "auto",
  size: rawSize = 64,
  placement = "edge",
  top = "40%",
  paused = false,
  boxProps,
  className,
  style,
}: AsideOrbProps) {
  const size = Math.round(rawSize);
  const reduced = useMedia("(prefers-reduced-motion: reduce)", prefersReducedMotion);
  const sysLook = useMedia("(prefers-color-scheme: dark)", systemLook);
  const look = lookProp ?? sysLook;
  const useGL = renderer === "gl" || (renderer === "auto" && hasWebGL2());
  const box = useRef<HTMLDivElement>(null);
  const [scope, animate] = useAnimate();

  // Gaze: the pointing target wins; otherwise idle eyes drift toward the cursor.
  const [cursorGaze, setCursorGaze] = useState<Point | null>(null);
  useEffect(() => {
    if (mood !== "idle" || pointAt) {
      setCursorGaze(null);
      return;
    }
    let raf = 0;
    const on = (e: PointerEvent) => {
      cancelAnimationFrame(raf);
      raf = requestAnimationFrame(() => {
        const r = box.current?.getBoundingClientRect();
        if (!r) return;
        const dx = e.clientX - (r.left + r.width / 2);
        const dy = e.clientY - (r.top + r.height / 2);
        const d = Math.hypot(dx, dy) || 1;
        const k = Math.min(1, d / 500) * 0.7;
        setCursorGaze({ x: (dx / d) * k, y: (-dy / d) * k });
      });
    };
    addEventListener("pointermove", on);
    return () => {
      removeEventListener("pointermove", on);
      cancelAnimationFrame(raf);
    };
  }, [mood, !!pointAt]);

  let gaze = cursorGaze;
  if (pointAt && box.current) {
    const r = box.current.getBoundingClientRect();
    const at = centerOf(toRect(pointAt));
    const dx = at.x - (r.left + r.width / 2);
    const dy = at.y - (r.top + r.height / 2);
    const d = Math.hypot(dx, dy) || 1;
    gaze = { x: dx / d, y: -dy / d };
  }

  // Dock and undock.
  const first = useRef(true);
  useEffect(() => {
    if (placement !== "edge" || !scope.current) return;
    const x = docked ? Math.round(size / 2) : -MOTION.floatGapPx;
    if (first.current) {
      first.current = false;
      animate(scope.current, { x }, { duration: 0 });
      return;
    }
    if (reduced) {
      animate(scope.current, { opacity: [1, 0, 1] }, { duration: 0.12 });
      animate(scope.current, { x }, { duration: 0, delay: 0.06 });
      return;
    }
    animate(
      scope.current,
      { x },
      docked
        ? { duration: MOTION.dockMs / 1000, ease: MOTION.dockEase }
        : { duration: MOTION.undockMs / 1000, ease: MOTION.undockEase },
    );
  }, [docked, placement, size, reduced]);

  const origin = useCallback(() => {
    const r = box.current?.getBoundingClientRect();
    return r ? { c: { x: r.left + r.width / 2, y: r.top + r.height / 2 }, r: r.width / 2 } : null;
  }, []);

  // The screenshot frame follows the orb when there's no region to frame.
  const [selfRect, setSelfRect] = useState<Rect | null>(null);
  const frameSelf = mood === "screenshot" && !capture;
  useEffect(() => {
    if (!frameSelf) {
      setSelfRect(null);
      return;
    }
    let raf = 0;
    let last = "";
    const tick = () => {
      const r = box.current?.getBoundingClientRect();
      if (r) {
        const pad = r.width * 0.22;
        const next = { x: r.left - pad, y: r.top - pad, width: r.width + pad * 2, height: r.height + pad * 2 };
        const key = `${next.x.toFixed(1)},${next.y.toFixed(1)},${next.width.toFixed(1)}`;
        if (key !== last) {
          last = key;
          setSelfRect(next);
        }
      }
      raf = requestAnimationFrame(tick);
    };
    tick();
    return () => cancelAnimationFrame(raf);
  }, [frameSelf]);

  const frame = mood === "screenshot" ? (capture ?? selfRect) : null;
  // The canvas is about 1.5x the orb (room for tilt, breathing, aura, shadow), sized and placed on
  // whole pixels so the browser never resamples it.
  const glPad = Math.round(size * 0.25);
  const glPx = size + glPad * 2;
  const floating = placement === "edge" && !docked && !reduced;
  const lite = <OrbLite mood={mood} look={look} gaze={gaze} reduced={reduced} size={size} />;

  return (
    <LazyMotion features={domAnimation}>
      <div
        ref={scope}
        className={`aside-orb aside-orb--${placement} ${className ?? ""}`}
        style={{ "--size": `${size}px`, "--half": `${Math.round(size / 2)}px`, top: placement === "edge" ? top : undefined, ...style } as CSSProperties}
        data-mood={mood}
      >
        <div {...boxProps} ref={box} className={`aside-orb__box${floating ? " aside-orb__box--bob" : ""}`}>
          {useGL ? (
            <div className="aside-orb__gl" style={{ width: glPx, height: glPx, left: -glPad, top: -glPad }}>
              <Suspense fallback={lite}>
                <OrbGL mood={mood} look={look} gaze={gaze} reduced={reduced} paused={paused} />
              </Suspense>
            </div>
          ) : (
            lite
          )}
        </div>
      </div>
      <Pointer target={pointAt} origin={origin} tint={MOOD[mood].edge} dark={look === "ink"} reduced={reduced} />
      <CaptureFrame rect={frame} color={LOOK[look].bracket} reduced={reduced} />
    </LazyMotion>
  );
}
