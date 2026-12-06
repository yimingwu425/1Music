/**
 * MeloX-inspired physical motion primitives for 1Music.
 *
 * Includes:
 * - Normalized critically-damped spring with initial-velocity compensation
 *   (matching MeloXPlayerTransitionSpec.kt, k = 6).
 * - Asymmetric underdamped springs (BottomBarCollapseBounce = 0.30,
 *   BottomBarExpandBounce = 0.245, MiniPlayerRevealBounce = 0.34).
 * - Interruptible requestAnimationFrame SpringDriver preserving velocity.
 */

export const MELOX_SPRINGS = {
  bottomBarCollapseBounce: 0.30,
  bottomBarExpandBounce: 0.245,
  bottomBarStiffness: 250,
  miniPlayerRevealBounce: 0.34,
  miniPlayerRevealStiffness: 300,
  overscrollStiffness: 150,
  overscrollDamping: 0.86,
  playPauseReboundStiffness: 420,
  playPauseReboundDamping: 0.56,
  playPauseRapidStiffness: 560,
  playPauseRapidDamping: 0.72,
  lyricRevealStiffness: 320,
  lyricRevealDamping: 1.0,
} as const;

export const PLAYER_TRANSITION_TIERS = [270, 360, 460, 600, 780] as const;

export function bounceToDampingRatio(bounce: number): number {
  return Math.max(0.05, Math.min(1, 1 - bounce));
}

/**
 * Normalized critically-damped spring curve with initial-velocity boost alpha:
 * x(f) = [1 - (1 + (1 - alpha) * k * f) * exp(-k * f)] / End
 */
export function evaluateMeloXPlayerEasing(f: number, k = 6, alpha = 0.35): number {
  if (f <= 0) return 0;
  if (f >= 1) return 1;
  const end = 1 - (1 + (1 - alpha) * k) * Math.exp(-k);
  const z = k * f;
  const val = 1 - (1 + (1 - alpha) * z) * Math.exp(-z);
  return Math.max(0, Math.min(1, val / end));
}

/**
 * Parabolic iOS overscroll damping curve (SonifyOverScroll.kt, p = 50).
 */
export function parabolaScrollEasing(
  currentOffset: number,
  delta: number,
  p = 50,
  density = 2,
): number {
  const realP = Math.max(1, p * density);
  const mid = Math.abs(currentOffset + delta * 0.5);
  const ratio = realP / (realP + Math.sqrt(realP * mid));
  if (currentOffset === 0 || Math.sign(currentOffset) === Math.sign(delta)) {
    return currentOffset + delta * ratio;
  }
  return currentOffset + delta;
}

export interface SpringParams {
  stiffness: number;
  dampingRatio: number;
  precision?: number;
}

export interface SpringState {
  value: number;
  velocity: number;
}

/**
 * Semi-implicit Euler sub-stepped spring integration (stable at any refresh rate 60–240Hz).
 */
export function stepSpring(
  state: SpringState,
  target: number,
  dtSec: number,
  params: SpringParams,
): { state: SpringState; settled: boolean } {
  const clampedDt = Math.min(Math.max(dtSec, 0.001), 0.05);
  const stiffness = params.stiffness;
  const damping = 2 * params.dampingRatio * Math.sqrt(stiffness);
  const precision = params.precision ?? 0.001;

  // Substep for rock-solid numerical stability
  const steps = 4;
  const h = clampedDt / steps;
  let x = state.value;
  let v = state.velocity;
  for (let i = 0; i < steps; i++) {
    const accel = -stiffness * (x - target) - damping * v;
    v += accel * h;
    x += v * h;
  }

  const settled = Math.abs(x - target) < precision && Math.abs(v) < precision * 10;
  if (settled) {
    return { state: { value: target, velocity: 0 }, settled: true };
  }
  return { state: { value: x, velocity: v }, settled: false };
}

/**
 * Compute critically-damped spring stiffness ω² from a wall-clock duration in milliseconds,
 * matching MeloX `PLAYER_SETTLE_99_K = 6.2 / durationSec`.
 */
export function playerSettleSpring(durationMs: number): SpringParams {
  const sec = Math.max(0.18, durationMs / 1000);
  const omega = 6.2 / sec;
  return {
    stiffness: omega * omega,
    dampingRatio: 1.0,
    precision: 0.001,
  };
}

/**
 * Interruptible rAF spring animator preserving momentum across mid-flight target reversals.
 */
export class SpringDriver {
  private state: SpringState;
  private target: number;
  private params: SpringParams;
  private rafId: number | null = null;
  private lastTs = 0;
  private onUpdate: (value: number) => void;
  private onComplete?: () => void;

  constructor(initialValue: number, onUpdate: (value: number) => void) {
    this.state = { value: initialValue, velocity: 0 };
    this.target = initialValue;
    this.params = playerSettleSpring(460);
    this.onUpdate = onUpdate;
  }

  get value(): number {
    return this.state.value;
  }

  setValue(value: number): void {
    this.stop();
    this.state = { value, velocity: 0 };
    this.target = value;
  }

  snap(value: number): void {
    this.setValue(value);
    this.onUpdate(value);
  }

  animateTo(
    target: number,
    params: SpringParams,
    opts?: { initialVelocity?: number; reduceMotion?: boolean; onComplete?: () => void },
  ): void {
    this.target = target;
    this.params = params;
    this.onComplete = opts?.onComplete;
    if (opts?.initialVelocity !== undefined) {
      this.state.velocity = opts.initialVelocity;
    }
    if (opts?.reduceMotion) {
      this.snap(target);
      opts.onComplete?.();
      return;
    }
    if (this.rafId === null) {
      this.lastTs = performance.now();
      this.rafId = requestAnimationFrame(this.tick);
    }
  }

  stop(): void {
    if (this.rafId !== null) {
      cancelAnimationFrame(this.rafId);
      this.rafId = null;
    }
    this.state.velocity = 0;
  }

  private tick = (now: number): void => {
    const dt = (now - this.lastTs) / 1000;
    this.lastTs = now;
    const { state, settled } = stepSpring(this.state, this.target, dt, this.params);
    this.state = state;
    this.onUpdate(state.value);
    if (settled) {
      this.rafId = null;
      const cb = this.onComplete;
      this.onComplete = undefined;
      cb?.();
    } else {
      this.rafId = requestAnimationFrame(this.tick);
    }
  };
}
