/**
 * A typed number as people write it: a decimal comma or point, a true minus
 * sign as the labels show it ("−30°"), and a unit after it ("30 %", "2×").
 * Null when it holds no number.
 */
export function typedNumber(text: string): number | null {
  const match = /^\s*([+\-−]?)\s*(\d+(?:[.,]\d*)?|[.,]\d+)/.exec(text);
  if (!match) return null;
  const magnitude = Number(match[2]!.replace(',', '.'));
  return match[1] === '-' || match[1] === '−' ? -magnitude : magnitude;
}

/** `value` kept inside `min`–`max` and moved to the nearest step from `min`, without floating-point dust. */
export function snapToStep(value: number, min: number, max: number, step: number): number {
  const steps = Math.round((Math.min(Math.max(value, min), max) - min) / step);
  const snapped = Math.min(max, min + steps * step);
  const decimals = (String(step).split('.')[1] ?? '').length;
  return Number(snapped.toFixed(decimals));
}
