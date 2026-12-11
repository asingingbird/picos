import { describe, expect, it } from 'vitest';

import { snapToStep, typedNumber } from './slider-value';

describe('typedNumber', () => {
  it('reads numbers as people type them, units and true minus signs included', () => {
    expect(typedNumber('12')).toBe(12);
    expect(typedNumber(' 2,5 ')).toBe(2.5);
    expect(typedNumber('.5')).toBe(0.5);
    expect(typedNumber('−30°')).toBe(-30);
    expect(typedNumber('-0.25')).toBe(-0.25);
    expect(typedNumber('40 %')).toBe(40);
    expect(typedNumber('3×')).toBe(3);
    expect(typedNumber('')).toBeNull();
    expect(typedNumber('abc')).toBeNull();
  });
});

describe('snapToStep', () => {
  it('keeps a typed value inside the range, on a step counted from the minimum', () => {
    expect(snapToStep(500, 1, 200, 1)).toBe(200);
    expect(snapToStep(0, 1, 200, 1)).toBe(1);
    expect(snapToStep(2.26, 1.5, 8, 0.1)).toBe(2.3);
    expect(snapToStep(7, 5, 100, 5)).toBe(5);
    expect(snapToStep(-12.34, -45, 45, 0.1)).toBe(-12.3);
  });
});
