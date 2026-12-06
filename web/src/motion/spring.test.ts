import { describe, expect, it } from 'vitest';
import {
  MELOX_SPRINGS,
  PLAYER_TRANSITION_TIERS,
  bounceToDampingRatio,
  evaluateMeloXPlayerEasing,
  parabolaScrollEasing,
  playerSettleSpring,
  stepSpring,
} from './spring';

describe('MeloX motion spring physics', () => {
  it('evaluates critically-damped player easing monotonically from 0 to 1', () => {
    expect(evaluateMeloXPlayerEasing(0)).toBe(0);
    expect(evaluateMeloXPlayerEasing(-0.2)).toBe(0);
    expect(evaluateMeloXPlayerEasing(1)).toBe(1);
    expect(evaluateMeloXPlayerEasing(1.5)).toBe(1);

    let prev = 0;
    for (let i = 1; i <= 20; i++) {
      const val = evaluateMeloXPlayerEasing(i / 20);
      expect(val).toBeGreaterThanOrEqual(prev);
      expect(val).toBeLessThanOrEqual(1);
      prev = val;
    }
    // Fast initial launch characteristic of MeloX velocity-boosted easing
    expect(evaluateMeloXPlayerEasing(0.25)).toBeGreaterThan(0.35);
  });

  it('converges spring integration cleanly to target without divergence', () => {
    const params = playerSettleSpring(460);
    expect(params.dampingRatio).toBe(1.0);
    expect(params.stiffness).toBeGreaterThan(100);

    let state = { value: 0, velocity: 0 };
    let settled = false;
    for (let frame = 0; frame < 180; frame++) {
      const res = stepSpring(state, 1, 1 / 60, params);
      state = res.state;
      settled = res.settled;
      if (settled) break;
    }
    expect(settled).toBe(true);
    expect(state.value).toBe(1);
    expect(state.velocity).toBe(0);
  });

  it('applies parabolic resistance when pulling further into overscroll and 1:1 when reversing', () => {
    const first = parabolaScrollEasing(0, 40);
    const second = parabolaScrollEasing(first, 40);
    const delta1 = first - 0;
    const delta2 = second - first;

    expect(delta1).toBeGreaterThan(0);
    expect(delta2).toBeGreaterThan(0);
    // Pulling further encounters progressively stronger damping
    expect(delta2).toBeLessThan(delta1);

    // Pulling back towards zero moves linearly 1:1
    const reversed = parabolaScrollEasing(second, -20);
    expect(reversed).toBeCloseTo(second - 20, 5);
  });

  it('maps bounce values and exposes standard MeloX duration tiers', () => {
    expect(bounceToDampingRatio(MELOX_SPRINGS.bottomBarCollapseBounce)).toBeCloseTo(0.7, 5);
    expect(bounceToDampingRatio(MELOX_SPRINGS.bottomBarExpandBounce)).toBeCloseTo(0.755, 5);
    expect(PLAYER_TRANSITION_TIERS).toEqual([270, 360, 460, 600, 780]);
  });
});
