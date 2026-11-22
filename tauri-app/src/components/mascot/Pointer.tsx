import { useEffect, useId, useRef } from "react";
import { createPortal } from "react-dom";
import { MOTION, type Point, type Rect } from "./tokens";

type Origin = { c: Point; r: number };
type Curve = { p0: Point; p1: Point; p2: Point; p3: Point; w: number };

const rad = (deg: number) => (deg * Math.PI) / 180;
const clamp01 = (x: number) => Math.min(1, Math.max(0, x));
const smooth = (a: number, b: number, x: number) => {
  const t = clamp01((x - a) / (b - a));
  return t * t * (3 - 2 * t);
};
const easeOut = (t: number) => 1 - Math.pow(1 - t, 3);
const easeInOut = (t: number) => (t < 0.5 ? 4 * t * t * t : 1 - Math.pow(-2 * t + 2, 3) / 2);

export const toRect = (t: Point | Rect): Rect => ("width" in t ? t : { x: t.x, y: t.y, width: 0, height: 0 });
export const centerOf = (r: Rect): Point => ({ x: r.x + r.width / 2, y: r.y + r.height / 2 });

/** A soft arc from the side of the body facing the target, bowing gently (below when the target is level or lower). */
function arc({ c, r }: Origin, t: Point): Curve | null {
  const dx = t.x - c.x;
  const dy = t.y - c.y;
  const dist = Math.hypot(dx, dy);
  if (dist < r * 1.1) return null;
  const u = { x: dx / dist, y: dy / dist };
  const down = t.y >= c.y - r * 0.5;
  let bow = { x: -u.y, y: u.x };
  if ((bow.y > 0) !== down) bow = { x: -bow.x, y: -bow.y };
  const a = rad(35);
  const sd = { x: u.x * Math.cos(a) + bow.x * Math.sin(a), y: u.y * Math.cos(a) + bow.y * Math.sin(a) };
  const p0 = { x: c.x + sd.x * r * 0.95, y: c.y + sd.y * r * 0.95 };
  const reach = Math.min(dist * 0.35, r * 1.4 + 80);
  const sag = Math.min(dist * 0.2, r * 0.5 + 60);
  const back = Math.min(dist * 0.25, 90);
  return {
    p0,
    p1: { x: p0.x + sd.x * reach, y: p0.y + sd.y * reach },
    p2: { x: t.x + bow.x * sag - u.x * back, y: t.y + bow.y * sag - u.y * back },
    p3: t,
    w: Math.min(10, Math.max(3.5, r * 0.12)),
  };
}

function bez(k: Curve, t: number): Point {
  const m = 1 - t;
  const a = m * m * m;
  const b = 3 * m * m * t;
  const c = 3 * m * t * t;
  const d = t * t * t;
  return { x: a * k.p0.x + b * k.p1.x + c * k.p2.x + d * k.p3.x, y: a * k.p0.y + b * k.p1.y + c * k.p2.y + d * k.p3.y };
}

const f = (n: number) => n.toFixed(1);

/** A comet tail between t0 and t1 on the curve: nothing at t0, full width at t1. */
function tail(k: Curve, t0: number, t1: number, width: number) {
  if (t1 - t0 < 0.005) return "";
  const N = 28;
  const pts = Array.from({ length: N + 1 }, (_, i) => bez(k, t0 + ((t1 - t0) * i) / N));
  const left: string[] = [];
  const right: string[] = [];
  for (let i = 0; i <= N; i++) {
    const a = pts[Math.max(0, i - 1)];
    const b = pts[Math.min(N, i + 1)];
    let nx = -(b.y - a.y);
    let ny = b.x - a.x;
    const nl = Math.hypot(nx, ny) || 1;
    nx /= nl;
    ny /= nl;
    const half = (width / 2) * Math.pow(i / N, 1.4);
    left.push(`${f(pts[i].x + nx * half)} ${f(pts[i].y + ny * half)}`);
    right.push(`${f(pts[i].x - nx * half)} ${f(pts[i].y - ny * half)}`);
  }
  return `M${left[0]} L${left.slice(1).join(" L")} L${right.reverse().join(" L")} Z`;
}

type Props = {
  target: Point | Rect | null;
  /** Reads the orb's centre and radius in viewport px; called every frame while visible. */
  origin: () => Origin | null;
  tint: string;
  dark: boolean;
  reduced: boolean;
};

const MOTES = 4;

/**
 * Pointing without arrows: a spark of the orb's light glides to the target, trailing a short
 * comet tail, and blooms into a soft halo around it. While it holds, the halo breathes with the
 * orb and faint motes drift from the orb to it. On release everything fades.
 * Drawn imperatively every frame, so nothing re-renders in React while it moves.
 */
export function Pointer({ target, origin, tint, dark, reduced }: Props) {
  const id = useId().replace(/:/g, "");
  const svg = useRef<SVGSVGElement>(null);
  const live = useRef({ origin, reduced });
  live.current = { origin, reduced };
  const st = useRef({ last: null as Rect | null, startAt: -1, releaseAt: -1, raf: 0 });

  const key = target ? ("width" in target ? `${target.x},${target.y},${target.width},${target.height}` : `${target.x},${target.y}`) : "";
  const centerKey = target ? (() => {
    const c = centerOf(toRect(target));
    return `${Math.round(c.x / 24)},${Math.round(c.y / 24)}`;
  })() : "";

  // Follow the target's box every frame; restart the flight only when it moves somewhere new.
  useEffect(() => {
    const s = st.current;
    const now = performance.now();
    if (target) {
      s.last = toRect(target);
      s.startAt = now;
      s.releaseAt = -1;
    } else if (s.startAt >= 0 && s.releaseAt < 0) {
      s.releaseAt = now;
    }
    if (!s.raf) s.raf = requestAnimationFrame(frame);
  }, [centerKey, !!target]);

  useEffect(() => {
    if (target) st.current.last = toRect(target);
  }, [key]);

  useEffect(
    () => () => {
      cancelAnimationFrame(st.current.raf);
      st.current.raf = 0;
    },
    [],
  );

  function frame(now: number) {
    const s = st.current;
    const el = svg.current;
    s.raf = 0;
    if (!el) return;
    const { reduced: still } = live.current;
    const q = <T extends Element>(sel: string) => el.querySelector(sel) as T;
    const all = q<SVGGElement>("[data-p=all]");

    const o = live.current.origin();
    const T = s.last;
    if (!o || !T || s.startAt < 0) {
      all.setAttribute("opacity", "0");
      return;
    }
    const tc = centerOf(T);
    const k = arc(o, tc);
    const e = now - s.startAt;
    const travelMs = still ? 0 : MOTION.pointTravelMs;
    const p = travelMs ? easeInOut(clamp01(e / travelMs)) : 1;
    const bloom = easeOut(clamp01((e - travelMs * 0.82) / (still ? 120 : MOTION.pointBloomMs)));
    const release = s.releaseAt >= 0 ? clamp01((now - s.releaseAt) / (still ? 120 : MOTION.pointReleaseMs)) : 0;
    const fade = 1 - release;
    all.setAttribute("opacity", String(fade));

    // Spark and its tail.
    const spark = q<SVGGElement>("[data-p=spark]");
    const trail = q<SVGGElement>("[data-p=trail]");
    if (k && !still && release === 0) {
      const at = bez(k, p);
      const w = k.w;
      const sparkFade = 1 - smooth(0.0, 0.7, bloom);
      spark.setAttribute("opacity", String(sparkFade));
      spark.setAttribute("transform", `translate(${f(at.x)} ${f(at.y)}) scale(${f(1 - 0.5 * smooth(0.2, 1, bloom))})`);
      const tailFade = p < 1 ? 1 : 1 - smooth(0, 0.8, bloom);
      trail.setAttribute("opacity", String(tailFade));
      const d = tail(k, Math.max(0, p - 0.38), p, w * 1.1);
      for (const n of el.querySelectorAll("[data-d=tail]")) n.setAttribute("d", d);
      const g = q<SVGLinearGradientElement>(`#pg${id}`);
      const from = bez(k, Math.max(0, p - 0.38));
      g.setAttribute("x1", f(from.x));
      g.setAttribute("y1", f(from.y));
      g.setAttribute("x2", f(at.x));
      g.setAttribute("y2", f(at.y));
    } else {
      spark.setAttribute("opacity", "0");
      trail.setAttribute("opacity", "0");
    }

    // Halo: hugs the target's box (a soft circle for a bare point), breathing with the orb.
    const pad = T.width ? 6 : 0;
    const hw = T.width ? T.width + pad * 2 : 30;
    const hh = T.height ? T.height + pad * 2 : 30;
    const rr = Math.min(hh / 2, T.width ? 10 : 15);
    const breathe = still ? 1 : 0.78 + 0.22 * Math.sin((now / (MOTION.breatheSec * 1000)) * Math.PI * 2);
    const scale = 1.12 - 0.12 * bloom;
    const halo = q<SVGGElement>("[data-p=halo]");
    halo.setAttribute("opacity", String(bloom));
    halo.setAttribute("transform", `translate(${f(tc.x)} ${f(tc.y)}) scale(${f(scale)})`);
    for (const n of el.querySelectorAll<SVGRectElement>("[data-p=halo] rect")) {
      n.setAttribute("x", f(-hw / 2));
      n.setAttribute("y", f(-hh / 2));
      n.setAttribute("width", f(hw));
      n.setAttribute("height", f(hh));
      n.setAttribute("rx", f(rr));
    }
    q<SVGRectElement>("[data-p=glow]").setAttribute("opacity", String(0.55 * breathe + 0.15));

    // Motes drifting from the orb to the halo while it holds.
    const motes = q<SVGGElement>("[data-p=motes]");
    const moteIn = still ? 0 : smooth(0, 1, (e - travelMs - 300) / 600);
    motes.setAttribute("opacity", String(moteIn * 0.9));
    const circles = motes.querySelectorAll("circle");
    if (k && moteIn > 0) {
      circles.forEach((c, i) => {
        const ph = (now / 2800 + i / MOTES) % 1;
        const pt = bez(k, 0.06 + ph * 0.84);
        c.setAttribute("cx", f(pt.x));
        c.setAttribute("cy", f(pt.y));
        c.setAttribute("r", f(k.w * 0.3 * (0.6 + 0.4 * Math.sin(ph * Math.PI))));
        c.setAttribute("opacity", f(Math.sin(ph * Math.PI) * 0.75));
      });
    }

    const done = release >= 1;
    if (done) {
      s.startAt = -1;
      s.releaseAt = -1;
      all.setAttribute("opacity", "0");
      return;
    }
    s.raf = requestAnimationFrame(frame);
  }

  const light = dark ? "#fff3e6" : "#fffdf9";
  return createPortal(
    <svg ref={svg} className="aside-ribbon" aria-hidden>
      <defs>
        <linearGradient id={`pg${id}`} gradientUnits="userSpaceOnUse">
          <stop offset="0" stopColor={tint} stopOpacity="0" />
          <stop offset="0.55" stopColor={tint} stopOpacity="0.55" />
          <stop offset="1" stopColor={light} stopOpacity="0.95" />
        </linearGradient>
        <radialGradient id={`ps${id}`}>
          <stop offset="0" stopColor="#ffffff" stopOpacity="1" />
          <stop offset="0.35" stopColor={light} stopOpacity="0.95" />
          <stop offset="0.6" stopColor={tint} stopOpacity="0.55" />
          <stop offset="1" stopColor={tint} stopOpacity="0" />
        </radialGradient>
        <filter id={`pb${id}`} x="-50%" y="-50%" width="200%" height="200%">
          <feGaussianBlur stdDeviation="5" />
        </filter>
        <filter id={`pm${id}`} x="-100%" y="-100%" width="300%" height="300%">
          <feGaussianBlur stdDeviation="1.2" />
        </filter>
      </defs>
      <g data-p="all" opacity="0">
        <g data-p="trail" opacity="0">
          <path data-d="tail" fill={tint} opacity={dark ? 0.6 : 0.45} filter={`url(#pb${id})`} />
          <path data-d="tail" fill={`url(#pg${id})`} />
        </g>

        <g data-p="motes" opacity="0" fill={light} filter={`url(#pm${id})`} style={{ filter: `drop-shadow(0 0 3px ${tint})` }}>
          {Array.from({ length: MOTES }, (_, i) => (
            <circle key={i} r="0" />
          ))}
        </g>

        <g data-p="halo" opacity="0">
          {/* Outer glow in the core's colour. */}
          <rect data-p="glow" fill="none" stroke={tint} strokeWidth={dark ? 7 : 6} filter={`url(#pb${id})`} />
          {/* A whisper of tint inside. */}
          <rect fill={tint} fillOpacity={dark ? 0.12 : 0.08} />
          {/* Crisp warm-white edge. */}
          <rect fill="none" stroke={light} strokeWidth="1.5" strokeOpacity="0.95" style={{ filter: `drop-shadow(0 0 2px ${tint})` }} />
        </g>

        <g data-p="spark" opacity="0">
          <circle r="16" fill={`url(#ps${id})`} />
          <circle r="3.2" fill="#ffffff" />
        </g>
      </g>
    </svg>,
    document.body,
  );
}
