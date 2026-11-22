import { useEffect, useMemo, useRef } from "react";
import * as THREE from "three";
import { Canvas, useFrame } from "@react-three/fiber";
import { FLATTEN, LOOK, MOOD, MOTION, type Look, type Mood, type Point } from "./tokens";
import { Tween, easeInOut, easeOut } from "./tween";

export type OrbGLProps = {
  mood: Mood;
  look: Look;
  /** Where the eyes look, -1..1 on each axis (y up). Null = the mood's own gaze. */
  gaze: Point | null;
  reduced: boolean;
  /** Stop rendering entirely, e.g. while the window is hidden. */
  paused?: boolean;
};

/** The canvas is this much larger than the orb, to leave room for the tilt, breathing, glow and shadow. */
export const GL_CANVAS_SCALE = 1.5;

/** A unit sphere with the dock side (+x) pressed flat like a pebble. */
function pebble(w = 128, h = 96) {
  const g = new THREE.SphereGeometry(1, w, h);
  const p = g.attributes.position;
  for (let i = 0; i < p.count; i++) {
    const x = p.getX(i);
    if (x > FLATTEN.from) p.setX(i, FLATTEN.from + (x - FLATTEN.from) * FLATTEN.keep);
  }
  g.computeVertexNormals();
  return g;
}

function hexRgb(hex: string): [number, number, number] {
  const n = parseInt(hex.slice(1), 16);
  return [((n >> 16) & 255) / 255, ((n >> 8) & 255) / 255, (n & 255) / 255];
}

/** Core colour in sRGB, with Ink's saturation boost. */
function coreRgb(hex: string, look: Look): [number, number, number] {
  const c = new THREE.Color(hex);
  const hsl = { h: 0, s: 0, l: 0 };
  c.getHSL(hsl, THREE.SRGBColorSpace);
  c.setHSL(hsl.h, Math.min(1, hsl.s * LOOK[look].satBoost), hsl.l, THREE.SRGBColorSpace);
  const out = { r: 0, g: 0, b: 0 };
  c.getRGB(out, THREE.SRGBColorSpace);
  return [out.r, out.g, out.b];
}

/*
 * The body is one shader. The core is a soft volume of light marched through the sphere
 * (so it sits inside the body and reads as depth, not a sticker), wrapped in a milky
 * frosted shell with a fresnel rim, a studio softbox highlight and a faint pearl sheen.
 * Nothing behind the window is sampled.
 */
const bodyVert = /* glsl */ `
  varying vec3 vObj;
  varying vec3 vCam;
  varying vec3 vN;
  varying vec3 vView;
  void main() {
    vObj = position;
    vCam = (inverse(modelMatrix) * vec4(cameraPosition, 1.0)).xyz;
    vec4 mv = modelViewMatrix * vec4(position, 1.0);
    vN = normalize(normalMatrix * normal);
    vView = -mv.xyz;
    gl_Position = projectionMatrix * mv;
  }`;

const bodyFrag = /* glsl */ `
  uniform vec3 uCenter;
  uniform vec3 uEdge;
  uniform vec3 uMilk;
  uniform vec3 uMilkEdge;
  uniform vec3 uRimColor;
  uniform float uIntensity;
  uniform float uSwirl;
  uniform float uTime;
  uniform float uRim;
  uniform float uSheen;
  uniform float uSpread;
  uniform vec3 uBand;
  uniform float uClear;
  uniform float uDark;
  varying vec3 vObj;
  varying vec3 vCam;
  varying vec3 vN;
  varying vec3 vView;

  const int STEPS = 24;

  float hash(vec3 p) {
    p = fract(p * 0.3183099 + 0.1);
    p *= 17.0;
    return fract(p.x * p.y * p.z * (p.x + p.y + p.z));
  }
  // Smooth value noise: gives the light inside soft, cloudy variation instead of a perfect blob.
  float noise(vec3 x) {
    vec3 i = floor(x);
    vec3 f = fract(x);
    f = f * f * (3.0 - 2.0 * f);
    return mix(
      mix(mix(hash(i), hash(i + vec3(1, 0, 0)), f.x), mix(hash(i + vec3(0, 1, 0)), hash(i + vec3(1, 1, 0)), f.x), f.y),
      mix(mix(hash(i + vec3(0, 0, 1)), hash(i + vec3(1, 0, 1)), f.x), mix(hash(i + vec3(0, 1, 1)), hash(i + vec3(1, 1, 1)), f.x), f.y),
      f.z);
  }

  void main() {
    vec3 ro = vObj;
    vec3 rd = normalize(vObj - vCam);
    float b = dot(ro, rd);
    float c = dot(ro, ro) - 1.0;
    float tFar = max(-b + sqrt(max(b * b - c, 0.0)), 0.0);

    // March the core's light through the body: a broad, cloudy glow that fills most of it.
    float glow = 0.0;
    vec3 emit = vec3(0.0);
    float dt = tFar / float(STEPS);
    vec3 drift = vec3(0.0, uTime * 0.06, uTime * 0.04);
    for (int i = 0; i < STEPS; i++) {
      vec3 p = ro + rd * dt * (float(i) + 0.5);
      float r2 = dot(p, p);
      float ang = atan(p.y, p.x);
      float sw = 1.0 + uSwirl * 0.45 * sin(ang * 2.0 + sqrt(r2) * 7.0 - uTime * ${((2 * Math.PI) / MOTION.swirlSec).toFixed(4)});
      float cl = noise(p * 2.3 + drift);
      float d = exp(-r2 / (0.5 * uSpread)) * sw * (0.7 + 0.6 * cl);
      emit += mix(uEdge, uCenter, clamp(exp(-r2 / (0.16 * uSpread)) * (0.75 + 0.5 * cl), 0.0, 1.0)) * d;
      glow += d;
    }
    vec3 core = emit / max(glow, 1e-4);
    glow *= dt / (1.2 * mix(1.0, 1.2, clamp(uSpread - 1.0, 0.0, 1.0)));
    // Above 1 the light pushes toward its own centre colour; below 1 it sinks back into the shell.
    core = mix(core, uCenter, clamp((uIntensity - 1.0) * 1.2, 0.0, 0.6));
    float k = clamp(glow * min(uIntensity, 1.0) * 1.1, 0.0, 1.0);

    vec3 n = normalize(vN);
    vec3 v = normalize(vView);
    float facing = clamp(dot(n, v), 0.0, 1.0);
    float fres = 1.0 - facing;

    // Soft pearl shell: warm grey, gently lit from the upper left, deeper toward the lower right.
    vec3 key = normalize(vec3(-0.55, 0.65, 0.6));
    float wrap = 0.5 + 0.5 * dot(n, key);
    vec3 shell = uMilk * (0.9 + 0.14 * wrap);
    vec3 col = mix(shell, core, smoothstep(0.0, 0.95, k) * (0.7 + 0.22 * uDark));
    // The light bleeds through the frost, so colour reaches well into the shell.
    col = mix(col, core, k * 0.15 * (1.0 - 0.5 * fres));
    // Frost veil: the light is seen through frosted glass, so it reads pastel, not candy.
    col = mix(col, shell * 1.04, 0.2 * (1.0 - uDark));

    // Happy floods the whole body with light: a bright centre and a warm ring at the edge.
    float flood = clamp((uSpread - 1.0) / 0.9, 0.0, 1.0);
    vec3 lit = mix(mix(uCenter * 1.04, uEdge, uDark * 0.35), uEdge, smoothstep(0.15 - uDark * 0.1, 0.97, fres));
    col = mix(col, lit, flood * 0.9);
    k = max(k, flood);

    // Edge: a soft, slightly darker glass band (no hard outline), with a faint lighter
    // refraction ring just inside it and a pearl tint.
    float edge = smoothstep(0.5, 1.0, fres);
    col = mix(col, uBand, edge * 0.42 * (1.0 - k * 0.55));
    col += 0.05 * exp(-pow((fres - 0.8) / 0.07, 2.0)) * (1.0 - uDark * 0.5);
    col += uSheen * edge * (0.5 + 0.5 * cos(6.2831 * (fres * 1.4 + n.y * 0.3 + vec3(0.0, 0.33, 0.67))) - 0.3);
    col *= 0.92 + 0.08 * smoothstep(-0.9, 0.3, n.y);

    // A broad soft sheen at the upper left rather than a hot spot, and a gentle rim (stronger in Ink).
    vec3 r = reflect(-v, n);
    float s = dot(r, key);
    col += smoothstep(0.55, 0.98, s) * 0.13;
    col += uRimColor * pow(fres, 3.0) * uRim * 0.45;

    // Translucent toward the silhouette, and the silhouette itself is soft.
    float alpha = 1.0 - smoothstep(0.55, 0.97, fres) * uClear * (1.0 - k * 0.6);
    // Antialias the silhouette over about one and a half screen pixels: crisp, not blurred.
    float px = fwidth(fres) * 1.5;
    alpha *= 1.0 - smoothstep(1.0 - px, 1.0, fres);

    gl_FragColor = vec4(col, alpha);
  }`;

const planeVert = /* glsl */ `
  varying vec2 vUv;
  void main() {
    vUv = uv;
    gl_Position = projectionMatrix * modelViewMatrix * vec4(position, 1.0);
  }`;

const EYE_PLANE = new THREE.Vector2(1.6, 0.9);

const eyeFrag = /* glsl */ `
  uniform vec3 uColor;
  uniform vec3 uShape;
  uniform vec2 uLook;
  uniform float uRight;
  uniform float uBlink;
  uniform vec2 uPlane;
  varying vec2 vUv;

  float arc(vec2 p, float r, float th) {
    return p.y >= 0.0 ? abs(length(p) - r) - th : length(vec2(abs(p.x) - r, p.y)) - th;
  }

  float eye(vec2 p) {
    vec2 ab = vec2(0.06, 0.1 * (1.0 - 0.9 * uBlink));
    float oval = (length(p / ab) - 1.0) * min(ab.x, ab.y);
    float happy = arc(p - vec2(0.0, -0.035), 0.08, 0.024);
    float closed = arc(vec2(p.x, 0.035 - p.y), 0.08, 0.024);
    return oval * uShape.x + happy * uShape.y + closed * uShape.z;
  }

  void main() {
    vec2 p = (vUv - 0.5) * uPlane - uLook * vec2(0.08, 0.06);
    vec2 pl = p - vec2(-0.33, 0.02);
    vec2 pr = (p - vec2(0.33, 0.02)) / uRight;
    float dl = eye(pl);
    float dr = eye(pr) * uRight;
    float d = min(dl, dr);
    // Soft edges, like a bead seen through frosted glass, not a vector shape.
    float aa = fwidth(d) * 0.85 + 0.0012;
    float a = 1.0 - smoothstep(-aa, aa, d);
    // A faint glossy lift at the top of each bead.
    vec2 q = dl < dr ? pl : pr;
    float gloss = smoothstep(0.02, 0.09, q.y) * smoothstep(0.0, -0.03, d) * 0.35;
    gl_FragColor = vec4(uColor * (1.0 + gloss), a * 0.93);
  }`;

// Light the core throws past the body when it's bright (happy, and the Ink look).
const haloFrag = /* glsl */ `
  uniform vec3 uColor;
  uniform float uOpacity;
  varying vec2 vUv;
  void main() {
    float d = length((vUv - 0.5) * 2.0);
    float a = pow(1.0 - smoothstep(0.55, 1.0, d), 2.0) * uOpacity;
    gl_FragColor = vec4(uColor, a);
  }`;

const shadowFrag = /* glsl */ `
  uniform float uOpacity;
  uniform vec3 uColor;
  varying vec2 vUv;
  void main() {
    float d = length((vUv - 0.5) * 2.0);
    float a = pow(1.0 - smoothstep(0.0, 1.0, d), 2.0) * uOpacity;
    gl_FragColor = vec4(uColor, a);
  }`;

type Uniforms = { [name: string]: THREE.IUniform };

const SHELL = {
  paper: { milk: [0.885, 0.88, 0.885], edge: [0.975, 0.978, 0.985], band: [0.74, 0.725, 0.725], clear: 0.55, sheen: 0.07, shadow: [0.25, 0.2, 0.16], shadowOpacity: 0.22 },
  ink: { milk: [0.2, 0.205, 0.235], edge: [0.33, 0.335, 0.37], band: [0.1, 0.1, 0.12], clear: 0.35, sheen: 0.06, shadow: [0, 0, 0], shadowOpacity: 0.5 },
} as const;

function Orb({ mood, look, gaze, reduced }: OrbGLProps) {
  const body = useRef<THREE.Group>(null!);
  const shadow = useRef<THREE.Mesh>(null!);
  // Uniforms are always read back from the materials: React may build the memo twice in dev,
  // and three keeps whichever object the material was compiled with.
  const bodyMat = useRef<THREE.ShaderMaterial>(null!);
  const eyeMat = useRef<THREE.ShaderMaterial>(null!);
  const haloMat = useRef<THREE.ShaderMaterial>(null!);
  const shadowMat = useRef<THREE.ShaderMaterial>(null!);
  const geo = useMemo(() => pebble(), []);
  const L = LOOK[look];

  const bodyU = useMemo(
    () => ({
      uCenter: { value: new THREE.Vector3() },
      uEdge: { value: new THREE.Vector3() },
      uMilk: { value: new THREE.Vector3() },
      uMilkEdge: { value: new THREE.Vector3() },
      uRimColor: { value: new THREE.Vector3() },
      uIntensity: { value: 1 },
      uSwirl: { value: 0 },
      uTime: { value: 0 },
      uRim: { value: 0 },
      uSheen: { value: 0 },
      uSpread: { value: 1 },
      uBand: { value: new THREE.Vector3() },
      uClear: { value: 0 },
      uDark: { value: 0 },
    }),
    [],
  );
  const eyeU = useMemo(
    () => ({
      uColor: { value: new THREE.Vector3() },
      uShape: { value: new THREE.Vector3(1, 0, 0) },
      uLook: { value: new THREE.Vector2() },
      uRight: { value: 1 },
      uBlink: { value: 0 },
      uPlane: { value: EYE_PLANE },
    }),
    [],
  );
  const haloU = useMemo(() => ({ uColor: { value: new THREE.Vector3() }, uOpacity: { value: 0 } }), []);
  const shadowU = useMemo(() => ({ uColor: { value: new THREE.Vector3() }, uOpacity: { value: 0 } }), []);

  const target = (m: Mood, lk: Look) => {
    const s = MOOD[m];
    return [...coreRgb(s.center, lk), ...coreRgb(s.edge, lk), s.brightness * LOOK[lk].coreBoost, s.swirl, s.spread];
  };
  const eyeTarget = (m: Mood, g: Point | null) => {
    const s = MOOD[m];
    const at = g ?? s.gaze;
    return [s.eyes.oval, s.eyes.arch, s.eyes.closed, s.rightEye, at.x, at.y];
  };

  const anim = useRef<{ color: Tween; eye: Tween; tilt: Tween; nextBlink: number; blinkAt: number } | null>(null);
  if (!anim.current) {
    anim.current = {
      color: new Tween(target(mood, look), MOTION.colorMs, easeInOut),
      eye: new Tween(eyeTarget(mood, gaze), MOTION.eyeMs, easeOut),
      tilt: new Tween([MOOD[mood].tilt], MOTION.tiltMs, easeInOut),
      nextBlink: performance.now() + MOTION.blinkMinMs,
      blinkAt: -1,
    };
  }

  useEffect(() => {
    const now = performance.now();
    anim.current!.color.set(target(mood, look), now);
    anim.current!.tilt.set([MOOD[mood].tilt], now);
  }, [mood, look]);

  useEffect(() => {
    anim.current!.eye.set(eyeTarget(mood, gaze), performance.now());
  }, [mood, gaze?.x, gaze?.y]);

  // Look uniforms are applied every frame (cheap), so they can never go stale.
  const applyLook = (bodyU: Uniforms, eyeU: Uniforms, shadowU: Uniforms) => {
    const S = SHELL[look];
    bodyU.uMilk.value.set(...S.milk);
    bodyU.uMilkEdge.value.set(...S.edge);
    bodyU.uSheen.value = S.sheen;
    bodyU.uBand.value.set(...S.band);
    bodyU.uClear.value = S.clear;
    bodyU.uDark.value = look === "ink" ? 1 : 0;
    bodyU.uRimColor.value.set(...hexRgb(L.rimColor));
    bodyU.uRim.value = L.rim;
    eyeU.uColor.value.set(...hexRgb(L.eye));
    shadowU.uColor.value.set(...S.shadow);
    shadowU.uOpacity.value = S.shadowOpacity;
  };

  useFrame((state) => {
    const now = performance.now();
    const a = anim.current!;
    const t = state.clock.elapsedTime;

    const bodyU = bodyMat.current.uniforms;
    const eyeU = eyeMat.current.uniforms;
    const haloU = haloMat.current.uniforms;
    const shadowU = shadowMat.current.uniforms;
    applyLook(bodyU, eyeU, shadowU);
    const c = a.color.update(now);
    bodyU.uCenter.value.set(c[0], c[1], c[2]);
    bodyU.uEdge.value.set(c[3], c[4], c[5]);
    bodyU.uIntensity.value = c[6];
    bodyU.uSwirl.value = c[7];
    bodyU.uSpread.value = c[8];
    if (!reduced) bodyU.uTime.value = t;
    haloU.uColor.value.set(c[3], c[4], c[5]);
    // The shadow picks up a little of the core's light, like light on a real floor.
    const sh = SHELL[look].shadow;
    shadowU.uColor.value.set(sh[0] + (c[3] - sh[0]) * 0.35, sh[1] + (c[4] - sh[1]) * 0.35, sh[2] + (c[5] - sh[2]) * 0.35);
    haloU.uOpacity.value = Math.min(0.6, 0.14 + Math.max(0, (c[6] - 1) * 1.4 + (c[8] - 1) * 0.35));

    const e = a.eye.update(now);
    eyeU.uShape.value.set(e[0], e[1], e[2]);
    eyeU.uRight.value = e[3];
    eyeU.uLook.value.set(e[4], e[5]);

    // Blink: only from neutral eyes, in moods that blink.
    if (MOOD[mood].blinks && e[0] > 0.95 && now > a.nextBlink && a.blinkAt < 0) {
      a.blinkAt = now;
      a.nextBlink = now + MOTION.blinkMinMs + Math.random() * (MOTION.blinkMaxMs - MOTION.blinkMinMs);
    }
    if (a.blinkAt >= 0) {
      const k = (now - a.blinkAt) / MOTION.eyeMs;
      eyeU.uBlink.value = k >= 1 ? 0 : 1 - Math.abs(k * 2 - 1);
      if (k >= 1) a.blinkAt = -1;
    }

    const breathe = reduced ? 0 : (1 - Math.cos((t / MOTION.breatheSec) * Math.PI * 2)) / 2;
    body.current.scale.setScalar(1 + MOTION.breatheAmp * breathe);
    body.current.rotation.z = THREE.MathUtils.degToRad(a.tilt.update(now)[0]);
    shadow.current.scale.set(1 - 0.04 * breathe, 1 - 0.04 * breathe, 1);
  });

  return (
    <>
      <mesh ref={shadow} position={[0, -1.25, -0.4]} renderOrder={0}>
        <planeGeometry args={[2.2, 0.42]} />
        <shaderMaterial ref={shadowMat} vertexShader={planeVert} fragmentShader={shadowFrag} uniforms={shadowU} transparent depthWrite={false} />
      </mesh>

      <group ref={body}>
        <mesh position={[0, 0, -1.1]} renderOrder={1}>
          <planeGeometry args={[3.3, 3.3]} />
          <shaderMaterial ref={haloMat} vertexShader={planeVert} fragmentShader={haloFrag} uniforms={haloU} transparent depthWrite={false} />
        </mesh>

        <mesh geometry={geo} renderOrder={2}>
          <shaderMaterial ref={bodyMat} vertexShader={bodyVert} fragmentShader={bodyFrag} uniforms={bodyU} transparent />
        </mesh>

        <mesh position={[0, 0, 1.02]} renderOrder={3}>
          <planeGeometry args={[EYE_PLANE.x, EYE_PLANE.y]} />
          <shaderMaterial ref={eyeMat} vertexShader={planeVert} fragmentShader={eyeFrag} uniforms={eyeU} transparent depthTest={false} depthWrite={false} />
        </mesh>
      </group>
    </>
  );
}

export function OrbGL(props: OrbGLProps) {
  return (
    <Canvas
      frameloop={props.paused ? "never" : "always"}
      flat
      dpr={Math.min(3, (typeof devicePixelRatio === "number" ? devicePixelRatio : 1) * 2)}
      gl={{ alpha: true, antialias: true }}
      camera={{ fov: 28, position: [0, 0, 6] }}
      style={{ width: "100%", height: "100%", pointerEvents: "none" }}
    >
      <Orb {...props} />
    </Canvas>
  );
}
