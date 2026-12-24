// Motion answers a hand, not a key. This remembers which of the two someone uses, and where they clicked last.

export interface Click {
  readonly x: number;
  readonly y: number;
  readonly at: number;
}

let click: Click | undefined;

/** A map that appears later than this has nothing to do with the last click any more. */
const RECENT = 1500;
const ALONE = new Set(['Shift', 'Control', 'Alt', 'Meta']);

/** Starts to watch. The root element says `data-by="keyboard"` while someone works with the keyboard. */
export const watchHands = (): void => {
  const root = document.documentElement;
  const options = { capture: true, passive: true };
  const press = ({ clientX: x, clientY: y, timeStamp: at }: PointerEvent) => {
    root.dataset.by = 'pointer';
    click = { x, y, at };
  };
  const type = ({ key }: KeyboardEvent) => {
    // Alone, these belong to a shortcut or to a click.
    if (ALONE.has(key)) return;
    root.dataset.by = 'keyboard';
    click = undefined;
  };
  window.addEventListener('pointerdown', press, options);
  window.addEventListener('keydown', type, options);
};

/** Where the last click was, when it was just now. */
export const recentClick = (now = performance.now()): Click | undefined =>
  click && now - click.at < RECENT ? click : undefined;
