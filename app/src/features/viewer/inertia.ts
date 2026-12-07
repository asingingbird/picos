/**
 * Inertial panning: after a drag is released, the image keeps moving and
 * slows down exponentially. Pure functions, so the motion is unit-tested.
 */
import type { Point } from './zoom';

/** How much of the end of a drag sets the release velocity, in ms. */
export const SAMPLE_WINDOW_MS = 100;
/** A pointer that rested this long before release does not glide. */
export const REST_MS = 50;
/** Speed falls to 1/e every this many ms, as in common kinetic scrolling. */
export const TAU_MS = 325;
/** Below this speed, in CSS pixels per ms, the glide stops. */
export const STOP_SPEED = 0.02;

/** A pointer position during a drag, with its event time in ms. */
export interface Sample {
  t: number;
  x: number;
  y: number;
}

/** Keeps only the samples that can still set the release velocity. */
export function recentSamples(samples: Sample[], now: number): Sample[] {
  return samples.filter((sample) => now - sample.t <= SAMPLE_WINDOW_MS);
}

/** The pointer's velocity at `now`, in CSS pixels per ms; zero if it rested before release. */
export function releaseVelocity(samples: Sample[], now: number): Point {
  const recent = recentSamples(samples, now);
  const first = recent[0];
  const last = recent[recent.length - 1];
  if (!first || !last || last.t <= first.t || now - last.t > REST_MS) return { x: 0, y: 0 };
  const elapsed = last.t - first.t;
  return { x: (last.x - first.x) / elapsed, y: (last.y - first.y) / elapsed };
}

export function isMoving(velocity: Point): boolean {
  return Math.hypot(velocity.x, velocity.y) >= STOP_SPEED;
}

/** How far a glide moves over `elapsed` ms, and its velocity afterwards. */
export function glide(velocity: Point, elapsed: number): { dx: number; dy: number; velocity: Point } {
  const decay = Math.exp(-elapsed / TAU_MS);
  const travel = TAU_MS * (1 - decay);
  return {
    dx: velocity.x * travel,
    dy: velocity.y * travel,
    velocity: { x: velocity.x * decay, y: velocity.y * decay },
  };
}
