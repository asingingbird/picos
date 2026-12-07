import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { Slideshow } from './slideshow.svelte';

describe('Slideshow', () => {
  let advances = 0;
  let slideshow: Slideshow;

  beforeEach(() => {
    vi.useFakeTimers();
    advances = 0;
    slideshow = new Slideshow({
      seconds: () => 4,
      advance: async () => {
        advances++;
      },
    });
  });

  afterEach(() => {
    slideshow.stop();
    vi.useRealTimers();
  });

  it('advances once per interval', async () => {
    slideshow.start();
    await vi.advanceTimersByTimeAsync(3_999);
    expect(advances).toBe(0);
    await vi.advanceTimersByTimeAsync(1);
    expect(advances).toBe(1);
    await vi.advanceTimersByTimeAsync(4_000);
    expect(advances).toBe(2);
  });

  it('counts each image from when it reaches the screen', async () => {
    slideshow.start();
    await vi.advanceTimersByTimeAsync(4_000);
    expect(advances).toBe(1);
    // The next image took 3 s to decode.
    await vi.advanceTimersByTimeAsync(3_000);
    slideshow.shown();
    await vi.advanceTimersByTimeAsync(3_999);
    expect(advances).toBe(1);
    await vi.advanceTimersByTimeAsync(1);
    expect(advances).toBe(2);
  });

  it('holds while paused and stops for good', async () => {
    slideshow.start();
    slideshow.togglePause();
    await vi.advanceTimersByTimeAsync(20_000);
    expect(advances).toBe(0);
    slideshow.togglePause();
    await vi.advanceTimersByTimeAsync(4_000);
    expect(advances).toBe(1);
    slideshow.stop();
    slideshow.shown();
    await vi.advanceTimersByTimeAsync(20_000);
    expect(advances).toBe(1);
    expect(slideshow.playing).toBe(false);
  });
});
