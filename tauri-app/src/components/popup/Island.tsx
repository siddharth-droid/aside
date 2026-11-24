import { useEffect, useRef, useState, type ReactNode } from "react";
import {
  animate,
  m,
  useMotionValue,
  useMotionValueEvent,
  useTransform,
  type AnimationPlaybackControls,
  type Transition,
} from "motion/react";
import * as motion from "@/lib/motion";

export type Visibility = "hidden" | "arriving" | "open" | "closing";
export type Shape = "pill" | "orb" | "panel";

const BAR = 56;
const ORB = 64;
const DROP = 12;
/** From the shrunk panel's centre to the floating orb's centre: the panel gap plus both halves. */
const FOLD_X = 16 + ORB / 2 + ORB / 2;
const PANEL_W = 420;

type Props = {
  vis: Visibility;
  shape: Shape;
  panelHeight: number;
  panelRadius: number;
  errorKey: number;
  streaming: boolean;
  reduce: boolean;
  onMoving: (moving: boolean) => void;
  bar: ReactNode;
  barInteractive: boolean;
  content: ReactNode;
  caption: ReactNode;
};

export function Island(props: Props) {
  const { vis, shape, panelHeight, panelRadius, errorKey, streaming, reduce, onMoving } = props;
  const W = useMotionValue(BAR);
  const H = useMotionValue(BAR);
  const X = useMotionValue(0);
  const scale = useMotionValue(1);
  const opacity = useMotionValue(0);
  const pulse = useMotionValue(0);
  const squash = useMotionValue(0);
  const [moving, setMoving] = useState(false);
  const run = useRef(0);
  const anims = useRef<AnimationPlaybackControls[]>([]);

  const target = (): [number, number] =>
    shape === "orb" ? [ORB, ORB] : shape === "panel" ? [PANEL_W, panelHeight] : [PANEL_W, BAR];

  const stopAll = () => {
    anims.current.forEach((a) => a.stop());
    anims.current = [];
  };
  const markMoving = (on: boolean) => {
    setMoving(on);
    onMoving(on);
  };

  const toTarget = (transition: Transition = motion.pill, delay = 0) => {
    const [w, h] = target();
    const id = ++run.current;
    stopAll();
    if (reduce) {
      W.jump(w);
      H.jump(h);
      return;
    }
    markMoving(true);
    const a = animate(W, w, { ...transition, delay });
    const b = animate(H, h, { ...transition, delay });
    anims.current = [a, b];
    Promise.all([a, b]).then(() => {
      if (id !== run.current) return;
      markMoving(false);
    });
  };

  useMotionValueEvent(W, "change", () => {
    const v = W.getVelocity() / motion.jellyVelocity;
    squash.set(reduce ? 0 : Math.max(-motion.jellyMax, Math.min(motion.jellyMax, v)));
  });
  const width = useTransform(() => W.get() * (1 + squash.get() * 0.25));
  const height = useTransform(() => H.get() * (1 - squash.get()));

  const radius = useTransform(() => {
    const w = W.get();
    const h = H.get();
    const round = Math.min(w, h) / 2;
    const flat = h <= BAR ? h / 2 : 28 + (panelRadius - 28) * Math.min(1, (h - BAR) / 64);
    const k = Math.max(0, Math.min(1, (w - ORB) / 32));
    return round + (flat - round) * k;
  });
  const barOpacity = useTransform(W, [100, 180], [0, 1]);

  useEffect(() => {
    if (vis !== "arriving") return;
    stopAll();
    const id = ++run.current;
    scale.jump(1);
    if (reduce) {
      const [w, h] = target();
      W.jump(w);
      H.jump(h);
      X.jump(0);
      opacity.jump(0);
      animate(opacity, 1, motion.reduced);
      return;
    }
    W.jump(DROP);
    H.jump(DROP);
    X.jump(DROP / 2 - ORB / 2);
    opacity.jump(1);
    markMoving(true);
    const drop = animate(0, 1, {
      duration: motion.dropMs / 1000,
      ease: motion.ease,
      onUpdate: (t) => {
        const s = DROP + (ORB - DROP) * t;
        W.set(s);
        H.set(s);
        X.set(s / 2 - ORB / 2);
      },
    });
    anims.current = [drop];
    const timer = window.setTimeout(() => {
      if (id !== run.current) return;
      X.set(0);
      toTarget();
    }, motion.widenAtMs);
    return () => window.clearTimeout(timer);
  }, [vis === "arriving"]);

  const wasClosing = useRef(false);
  useEffect(() => {
    if (vis === "closing") {
      wasClosing.current = true;
      return;
    }
    if (vis !== "open") return;
    if (wasClosing.current) {
      wasClosing.current = false;
      opacity.jump(1);
      scale.jump(1);
      X.jump(0);
    }
    toTarget();
  }, [vis, shape, panelHeight, panelRadius]);

  useEffect(() => {
    if (vis !== "closing") return;
    const id = ++run.current;
    stopAll();
    if (reduce) {
      animate(opacity, 0, motion.reduced);
      return;
    }
    markMoving(true);
    anims.current = [
      animate(W, ORB, { ...motion.snappy, delay: motion.closeShrinkDelay }),
      animate(H, ORB, { ...motion.snappy, delay: motion.closeShrinkDelay }),
      animate(X, FOLD_X, { ...motion.snappy, delay: motion.closeShrinkDelay }),
      animate(scale, motion.evaporateScale, motion.evaporate),
      animate(opacity, 0, motion.evaporate),
    ];
    return () => {
      if (id === run.current) stopAll();
    };
  }, [vis === "closing"]);

  useEffect(() => {
    if (vis !== "hidden") return;
    ++run.current;
    stopAll();
    opacity.jump(0);
    scale.jump(1);
    markMoving(false);
  }, [vis === "hidden"]);

  const breathing = vis === "open" && shape === "orb" && !reduce;
  useEffect(() => {
    if (!breathing) {
      if (vis === "open") animate(scale, 1, { duration: 0.2, ease: motion.ease });
      pulse.jump(0);
      return;
    }
    const a = animate(scale, [1, motion.breatheScale], motion.breathe);
    const b = animate(pulse, [0, 1], motion.breathe);
    return () => {
      a.stop();
      b.stop();
    };
  }, [breathing]);

  const errors = useRef(errorKey);
  useEffect(() => {
    if (errorKey > errors.current && !reduce && vis === "open") animate(X, motion.shake.keyframes, motion.shake.transition);
    errors.current = errorKey;
  }, [errorKey]);

  const showCaption = vis === "open";

  return (
    <>
      <m.div
        className="island"
        data-vis={vis}
        data-moving={moving || vis === "arriving" || vis === "closing" || undefined}
        data-hit={vis !== "hidden" || undefined}
        style={{ width, height, borderRadius: radius, x: X, scale, opacity }}
      >
        <div className="island-body" />
        <m.div className="island-pulse" style={{ opacity: pulse }} />
        <div className="island-motion-edge" />
        <div className="island-inner">
          <m.div
            className="island-bar"
            style={{ opacity: barOpacity, pointerEvents: props.barInteractive ? "auto" : "none" }}
          >
            {props.bar}
          </m.div>
          <div
            className="island-clip"
            data-open={shape === "panel" || undefined}
            data-streaming={(shape === "panel" && streaming) || undefined}
          >
            {props.content}
          </div>
        </div>
      </m.div>
      {showCaption && props.caption}
    </>
  );
}
