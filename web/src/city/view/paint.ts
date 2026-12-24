// Paints a scene onto a canvas, to paste it into a chat or a report. It looks like the page, without anything that moves.

import { FADED } from '../palette';
import type { Scene } from '../scene';
import { type LabelLook, stemOf } from './Picture';

const GROUND = '#4b2fe3';
const DEEP = '#1c0f70';
const FONT = '"Red Hat Display Variable", "Segoe UI", sans-serif';
const EDGE = 28;
const CAPTION = 44;

/** The colours of a label: its ground and its text. The same as in the style sheet. */
const LOOKS: Record<LabelLook['look'], readonly [string, string]> = {
  plain: [DEEP, '#ffffff'],
  affected: ['#ffe14a', DEEP],
  selected: ['#ffffff', '#a81d0d'],
  nobody: ['#ff8a78', DEEP],
  paper: ['#ffffff', DEEP],
  missing: ['#2f1bb0', '#e4deff'],
};

type Pen = CanvasRenderingContext2D;

/** Reads "matrix(1 2 3 4 5 6) translate(-12 -12)", which is all that the engine writes. */
export const steps = (transform: string): { name: string; numbers: number[] }[] =>
  [...transform.matchAll(/(\w+)\(([^)]*)\)/g)].map(([, name = '', numbers = '']) => ({
    name,
    numbers: numbers
      .trim()
      .split(/[\s,]+/)
      .map(Number),
  }));

const move = (pen: Pen, transform: string) => {
  for (const { name, numbers } of steps(transform)) {
    const [a = 1, b = 0, c = 0, d = 1, e = 0, f = 0] = numbers;
    if (name === 'matrix') pen.transform(a, b, c, d, e, f);
    if (name === 'translate') pen.translate(a, b);
  }
};

/** Draws in a state of its own, so that nothing leaks into what comes after. */
const apart = (pen: Pen, draw: () => void) => {
  pen.save();
  draw();
  pen.restore();
};

const parts = (pen: Pen, all: Scene['buildings'][number]['parts']) => {
  for (const { d, fill, stroke, width } of all) {
    const shape = new Path2D(d);
    if (fill !== 'none') {
      pen.fillStyle = fill;
      pen.fill(shape);
    }
    if (stroke) {
      pen.strokeStyle = stroke;
      pen.lineWidth = width ?? 1;
      pen.stroke(shape);
    }
  }
};

const world = (pen: Pen, scene: Scene) => {
  for (const ground of scene.grounds) {
    apart(pen, () => {
      pen.globalAlpha = ground.opacity;
      parts(pen, ground.parts);
      pen.fillStyle = '#ffffff';
      pen.font = `900 ${ground.text}px ${FONT}`;
      for (const { line, transform } of ground.name) {
        apart(pen, () => {
          move(pen, transform);
          pen.fillText(line, 0, 0);
        });
      }
    });
  }
  for (const line of scene.lines) {
    apart(pen, () => {
      const shape = new Path2D(line.d);
      pen.globalAlpha = line.running ? 1 : Math.max(line.opacity, FADED);
      pen.strokeStyle = line.colour;
      pen.lineWidth = line.width;
      pen.stroke(shape);
      if (!line.running) return;
      pen.strokeStyle = DEEP;
      pen.lineWidth = 2.5;
      pen.setLineDash([3, 13]);
      pen.stroke(shape);
    });
  }
  for (const building of scene.buildings) {
    parts(pen, building.parts);
    const { icon } = building;
    if (!icon) continue;
    apart(pen, () => {
      move(pen, icon.transform);
      pen.strokeStyle = icon.ink;
      pen.lineWidth = 2;
      pen.stroke(new Path2D(icon.d));
    });
  }
};

const tags = (pen: Pen, scene: Scene, labels: ReadonlyMap<string, LabelLook>) => {
  const { style } = scene;
  pen.textBaseline = 'middle';
  pen.strokeStyle = DEEP;
  pen.fillStyle = DEEP;
  pen.lineWidth = 2;
  for (const label of scene.labels) {
    const stem = stemOf(label);
    if (!stem) continue;
    pen.beginPath();
    pen.moveTo(stem.x1, stem.y1);
    pen.lineTo(stem.x2, stem.y2);
    pen.stroke();
    pen.beginPath();
    pen.arc(stem.x2, stem.y2, 3.5, 0, 2 * Math.PI);
    pen.fill();
  }
  for (const label of scene.labels) {
    const look = labels.get(label.id);
    const [back, ink] = LOOKS[look?.look ?? 'plain'];
    apart(pen, () => {
      pen.translate(label.x, label.y);
      pen.fillStyle = back;
      pen.beginPath();
      pen.roundRect(0, 0, label.width, label.height, label.height / 2);
      pen.fill();
      const middle = label.height / 2 + 0.5;
      const bold = `800 ${style.font}px ${FONT}`;
      const thin = `500 ${style.font}px ${FONT}`;
      const wide = (text: string, font: string) => {
        pen.font = font;
        return pen.measureText(text).width;
      };
      const icon = style.icon > 0 && look ? style.font + 3 : 0;
      const space = wide(' ', bold);
      const more = [label.place, label.count].filter(Boolean);
      const start = icon ? icon + style.gap : 0;
      const name = wide(label.name, bold);
      const rest = more.reduce((sum, text) => sum + style.gap + space + wide(text, thin), 0);
      // The same as on the page: everything together stands in the middle.
      let at = (label.width - start - name - rest) / 2;
      if (icon && look) {
        apart(pen, () => {
          pen.translate(at, middle - icon / 2 - 0.5);
          pen.scale(icon / 24, icon / 24);
          pen.strokeStyle = ink;
          pen.lineWidth = 2;
          pen.stroke(new Path2D(look.icon));
        });
      }
      at += start;
      pen.fillStyle = ink;
      pen.font = bold;
      pen.fillText(label.name, at, middle);
      at += name;
      pen.globalAlpha = 0.85;
      for (const text of more) {
        at += style.gap + space;
        pen.font = thin;
        pen.fillText(text, at, middle);
        at += wide(text, thin);
      }
    });
  }
};

/** The picture as a PNG, twice as sharp as the screen, with a line below it that says what it shows. */
export const paint = async (
  scene: Scene,
  labels: ReadonlyMap<string, LabelLook>,
  caption: string,
  note: string,
  sharp = 2,
): Promise<Blob> => {
  const canvas = document.createElement('canvas');
  canvas.width = Math.ceil((scene.width + 2 * EDGE) * sharp);
  canvas.height = Math.ceil((scene.height + 2 * EDGE + CAPTION) * sharp);
  const pen = canvas.getContext('2d');
  if (!pen) throw new Error('This browser cannot paint pictures.');
  await document.fonts.load(`900 20px ${FONT}`);
  pen.scale(sharp, sharp);
  pen.fillStyle = GROUND;
  pen.fillRect(0, 0, canvas.width, canvas.height);
  pen.lineJoin = 'round';
  pen.lineCap = 'round';
  pen.translate(EDGE, EDGE);
  apart(pen, () => {
    const [x = 0, y = 0] = scene.viewBox.split(' ').map(Number);
    pen.scale(scene.zoom, scene.zoom);
    pen.translate(-x, -y);
    world(pen, scene);
  });
  tags(pen, scene, labels);
  pen.textBaseline = 'alphabetic';
  // What it shows, and on the other side when that was true.
  const line = scene.height + CAPTION;
  pen.font = `500 14px ${FONT}`;
  const when = pen.measureText(note).width;
  pen.textAlign = 'right';
  pen.fillStyle = '#e4deff';
  pen.fillText(note, scene.width, line);
  pen.textAlign = 'left';
  pen.fillStyle = '#ffffff';
  pen.font = `800 16px ${FONT}`;
  pen.fillText(caption, 0, line, scene.width - when - 24);
  return new Promise((done, failed) => {
    canvas.toBlob((blob) => (blob ? done(blob) : failed(new Error('The picture could not be made.'))), 'image/png');
  });
};
