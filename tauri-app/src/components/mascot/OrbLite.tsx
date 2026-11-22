import type { CSSProperties } from "react";
import { LOOK, MOOD, type Look, type Mood, type Point } from "./tokens";

export type OrbLiteProps = {
  mood: Mood;
  look: Look;
  gaze: Point | null;
  reduced: boolean;
  size: number;
};

/** Low-power orb: CSS gradients, blur and an SVG face. Same moods and timings as the 3D orb. */
export function OrbLite({ mood, look, gaze, reduced, size }: OrbLiteProps) {
  const m = MOOD[mood];
  const L = LOOK[look];
  const g = gaze ?? m.gaze;
  const style = {
    "--size": `${size}px`,
    "--core-center": m.center,
    "--core-edge": m.edge,
    "--core-strength": `${Math.min(100, m.brightness * L.coreBoost * 80)}%`,
    "--glass": L.glass,
    "--eye": L.eye,
    "--tilt": `${m.tilt}deg`,
    "--look-x": `${g.x * size * 0.05}px`,
    "--look-y": `${-g.y * size * 0.04}px`,
    "--sat": L.satBoost,
  } as CSSProperties;

  // Eye geometry in a 100×100 box matching the 3D proportions.
  const eyeL = 31;
  const eyeR = 69;
  const eyeY = 49;

  return (
    <div className={`orb-lite orb-lite--${look}${reduced ? " orb-lite--still" : ""}${m.swirl ? " orb-lite--swirl" : ""}${m.blinks ? " orb-lite--blinks" : ""}`} style={style}>
      <div className="orb-lite__body">
        <div className="orb-lite__core" />
        <div className="orb-lite__frost" />
      </div>
      <svg className="orb-lite__face" viewBox="0 0 100 100" aria-hidden>
        <g className="orb-lite__eyes">
          <g className="orb-lite__shape" style={{ opacity: m.eyes.oval }}>
            <ellipse className="orb-lite__oval" cx={eyeL} cy={eyeY} style={{ rx: 3.1, ry: 5.2 }} />
            <ellipse
              className="orb-lite__oval"
              cx={eyeR}
              cy={eyeY}
              style={{ rx: 3.1 * m.rightEye, ry: 5.2 * m.rightEye }}
            />
          </g>
          <g className="orb-lite__shape orb-lite__stroke" style={{ opacity: m.eyes.arch }}>
            <path d={`M${eyeL - 4.5} ${eyeY + 1.5} a4.5 4.5 0 0 1 9 0`} />
            <path d={`M${eyeR - 4.5} ${eyeY + 1.5} a4.5 4.5 0 0 1 9 0`} />
          </g>
          <g className="orb-lite__shape orb-lite__stroke" style={{ opacity: m.eyes.closed }}>
            <path d={`M${eyeL - 4.5} ${eyeY - 1.5} a4.5 4.5 0 0 0 9 0`} />
            <path d={`M${eyeR - 4.5} ${eyeY - 1.5} a4.5 4.5 0 0 0 9 0`} />
          </g>
        </g>
      </svg>
    </div>
  );
}
