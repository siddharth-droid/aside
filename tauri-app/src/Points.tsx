import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { emitTo, listen } from "@tauri-apps/api/event";
import { Pointer } from "@/components/mascot/Pointer";
import { MOOD, type Rect } from "@/components/mascot/tokens";
import "@/components/mascot/mascot.css";

type Spot = Rect & { label: string };
type Show = { points: Spot[]; orb: { x: number; y: number; r: number }; origin: { x: number; y: number }; scale: number };

/** Clicks this close to the current step count as clicking it. */
const SLOP = 8;
/** After the last step is clicked, the halos linger this long. */
const DONE_MS = 700;

/**
 * "Show me": a full-screen, click-through overlay that lights up things in the user's capture.
 * The current step gets the spark-and-halo from docs/mascot.md and a label; later steps wait as
 * faint numbered halos. Clicking inside the current step (the user really clicks their app; this
 * window never takes clicks) moves on, or re-captures the approved area in follow-along mode.
 */
export default function Points() {
  const [show, setShow] = useState<Show | null>(null);
  const [active, setActive] = useState(0);
  const [leaving, setLeaving] = useState(false);
  const [guiding, setGuiding] = useState(false);
  const stateRef = useRef({ show, active, guiding });
  stateRef.current = { show, active, guiding };
  const dark = matchMedia("(prefers-color-scheme: dark)").matches;
  const reduced = matchMedia("(prefers-reduced-motion: reduce)").matches;

  const report = (index: number, count: number) => emitTo("popup", "points-active", { index, count }).catch(() => {});

  useEffect(() => {
    const stops = [
      listen<Show>("points-show", (e) => {
        const fresh = stateRef.current.show?.points.length ?? 0;
        setShow(e.payload);
        setLeaving(false);
        if (!fresh) {
          setActive(0);
          report(0, e.payload.points.length);
        }
      }),
      listen<{ guiding: boolean; checking: boolean }>("points-guiding", (e) => {
        setGuiding(e.payload.guiding);
      }),
      listen("points-clear-now", () => {
        setShow(null);
        setActive(0);
        setLeaving(false);
      }),
      listen("points-hide", () => {
        setLeaving(true);
        setGuiding(false);
        window.setTimeout(() => {
          setShow(null);
          setActive(0);
        }, 300);
      }),
      listen<{ delta: number }>("points-step", (e) => {
        const { show, active } = stateRef.current;
        if (!show) return;
        const next = Math.max(0, Math.min(show.points.length - 1, active + e.payload.delta));
        setActive(next);
        report(next, show.points.length);
      }),
      listen<{ x: number; y: number }>("pointer-click", (e) => {
        const { show, active, guiding } = stateRef.current;
        const spot = show?.points[active];
        if (!show || !spot) return;
        const x = (e.payload.x - show.origin.x) / show.scale;
        const y = (e.payload.y - show.origin.y) / show.scale;
        const inside =
          x >= spot.x - SLOP && x <= spot.x + spot.width + SLOP && y >= spot.y - SLOP && y <= spot.y + spot.height + SLOP;
        if (!inside) return;
        if (active < show.points.length - 1) {
          setActive(active + 1);
          report(active + 1, show.points.length);
        } else if (guiding) {
          setShow(null);
          setActive(0);
          invoke("advance_guide").catch(() => {});
        } else {
          report(-1, show.points.length);
          window.setTimeout(() => {
            setLeaving(true);
            window.setTimeout(() => {
              setShow(null);
              setActive(0);
              invoke("finish_points").catch(() => {});
            }, 300);
          }, DONE_MS);
        }
      }),
    ];
    return () => stops.forEach((p) => p.then((f) => f()));
  }, []);

  if (!show) return null;
  const spot = show.points[active];
  const orb = show.orb;
  // The label sits under the halo, or above it when the halo is near the bottom of the screen.
  const below = spot && spot.y + spot.height + 44 < window.innerHeight;

  return (
    <div className="points" data-leaving={leaving || undefined}>
      {show.points.map((p, i) =>
        i === active ? null : (
          <div
            key={i}
            className="point-ghost"
            data-done={i < active || undefined}
            style={{ left: p.x - 6, top: p.y - 6, width: p.width + 12, height: p.height + 12 }}
          >
            <span>{i + 1}</span>
          </div>
        ),
      )}
      {spot && !leaving && (
        <>
          <Pointer
            target={{ x: spot.x, y: spot.y, width: spot.width, height: spot.height }}
            origin={() => ({ c: { x: orb.x, y: orb.y }, r: orb.r })}
            tint={MOOD.idle.edge}
            dark={dark}
            reduced={reduced}
          />
          <div
            className="point-label"
            style={{
              left: spot.x + spot.width / 2,
              top: below ? spot.y + spot.height + 14 : spot.y - 14,
              translate: below ? "-50% 0" : "-50% -100%",
            }}
          >
            {show.points.length > 1 && <b>{active + 1}</b>}
            <span>{spot.label || "Here"}</span>
            {guiding && <span style={{ opacity: 0.65 }}> · Esc to stop</span>}
          </div>
        </>
      )}
    </div>
  );
}
