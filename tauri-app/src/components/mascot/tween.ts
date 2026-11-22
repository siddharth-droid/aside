export type Ease = (t: number) => number;

export const easeInOut: Ease = (t) => (t < 0.5 ? 4 * t * t * t : 1 - Math.pow(-2 * t + 2, 3) / 2);
export const easeOut: Ease = (t) => 1 - Math.pow(1 - t, 3);

/** A fixed-duration tween over a list of numbers. Retargeting mid-flight starts from where it is now. */
export class Tween {
  private from: number[];
  private to: number[];
  private start = 0;
  value: number[];

  constructor(initial: number[], private ms: number, private ease: Ease) {
    this.from = [...initial];
    this.to = [...initial];
    this.value = [...initial];
  }

  set(target: number[], now: number, ms = this.ms) {
    if (target.every((v, i) => v === this.to[i])) return;
    this.from = [...this.value];
    this.to = [...target];
    this.start = now;
    this.ms = ms;
  }

  /** Jump straight to a value. */
  snap(target: number[]) {
    this.from = [...target];
    this.to = [...target];
    this.value = [...target];
  }

  update(now: number) {
    const t = this.ms <= 0 ? 1 : Math.min(1, Math.max(0, (now - this.start) / this.ms));
    const k = this.ease(t);
    for (let i = 0; i < this.value.length; i++) this.value[i] = this.from[i] + (this.to[i] - this.from[i]) * k;
    return this.value;
  }
}
