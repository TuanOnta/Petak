// Measures text with the real font.

import { estimate, type Measure } from '../labels';

const widths = new Map<string, number>();
let canvas: CanvasRenderingContext2D | null | undefined;

export const measure: Measure = (text, size, bold) => {
  canvas ??= document.createElement('canvas').getContext('2d');
  if (!canvas) return estimate(text, size, bold);
  const font = `${bold ? 800 : 500} 100px "Red Hat Display Variable", "Segoe UI", sans-serif`;
  const key = `${font} ${text}`;
  let width = widths.get(key);
  if (width === undefined) {
    canvas.font = font;
    width = canvas.measureText(text).width / 100;
    widths.set(key, width);
  }
  return width * size;
};

/** Widths change once the font has arrived, so nothing is measured before that. */
export const fontReady: Promise<void> = Promise.all([
  document.fonts.load('800 16px "Red Hat Display Variable"'),
  document.fonts.load('500 16px "Red Hat Display Variable"'),
]).then(
  () => widths.clear(),
  // Without the font, the fallback is measured, and that is fine.
  () => undefined,
);

/** The size of a heading whose first name should stay on one line. Very long names get smaller, and then wrap. */
export const headingSize = (name: string, room: number): number =>
  Math.max(24, Math.min(42, Math.floor(room / (measure(name, 1, true) * 1.02 - name.length * 0.03))));
