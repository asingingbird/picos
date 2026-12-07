import { describe, expect, it } from 'vitest';

import { glide, isMoving, releaseVelocity, REST_MS, SAMPLE_WINDOW_MS, TAU_MS } from './inertia';

describe('releaseVelocity', () => {
  it('measures the end of the drag, not its start', () => {
    const samples = [
      { t: 0, x: 0, y: 0 },
      { t: 500, x: 0, y: 0 }, // slow part, outside the window at release
      { t: 900, x: 100, y: 0 },
      { t: 980, x: 180, y: 40 },
    ];
    const velocity = releaseVelocity(samples, 990);
    expect(velocity.x).toBeCloseTo(80 / 80);
    expect(velocity.y).toBeCloseTo(40 / 80);
  });

  it('gives no glide when the pointer rested before release', () => {
    const samples = [
      { t: 0, x: 0, y: 0 },
      { t: 40, x: 200, y: 0 },
    ];
    expect(releaseVelocity(samples, 40 + REST_MS + 1)).toEqual({ x: 0, y: 0 });
  });

  it('needs two samples inside the window', () => {
    expect(releaseVelocity([{ t: 0, x: 0, y: 0 }], 10)).toEqual({ x: 0, y: 0 });
    expect(releaseVelocity([{ t: 0, x: 0, y: 0 }, { t: 10, x: 5, y: 0 }], 10 + SAMPLE_WINDOW_MS + 1)).toEqual({
      x: 0,
      y: 0,
    });
  });
});

describe('glide', () => {
  it('slows down and never travels further than velocity × TAU', () => {
    let velocity = { x: 2, y: -1 };
    let travelled = 0;
    for (let frame = 0; frame < 600 && isMoving(velocity); frame++) {
      const step = glide(velocity, 16);
      travelled += step.dx;
      expect(Math.abs(step.velocity.x)).toBeLessThan(Math.abs(velocity.x));
      velocity = step.velocity;
    }
    expect(isMoving(velocity)).toBe(false);
    expect(travelled).toBeGreaterThan(0.9 * 2 * TAU_MS);
    expect(travelled).toBeLessThanOrEqual(2 * TAU_MS);
  });

  it('does not depend on how the time is split into frames', () => {
    const once = glide({ x: 1, y: 0 }, 100);
    const first = glide({ x: 1, y: 0 }, 40);
    const second = glide(first.velocity, 60);
    expect(first.dx + second.dx).toBeCloseTo(once.dx);
    expect(second.velocity.x).toBeCloseTo(once.velocity.x);
  });
});
