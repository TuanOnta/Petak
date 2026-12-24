// Pages of a list.

import { useEffect, useState } from 'react';
import { ui } from './parts';
import { number } from './words';

/** How many rows of this height fit on the screen, next to everything that is not a row. */
export const useRows = (rowHeight: number, rest: number, least = 6, most = 50): number => {
  const fits = () => Math.max(least, Math.min(most, Math.floor((window.innerHeight - rest) / rowHeight)));
  const [rows, setRows] = useState(fits);
  // biome-ignore lint/correctness/useExhaustiveDependencies: the numbers never change while a page is open
  useEffect(() => {
    let timer: ReturnType<typeof setTimeout>;
    const later = () => {
      clearTimeout(timer);
      timer = setTimeout(() => setRows(fits()), 200);
    };
    window.addEventListener('resize', later);
    return () => {
      clearTimeout(timer);
      window.removeEventListener('resize', later);
    };
  }, []);
  return rows;
};

interface PagerProps {
  readonly first: number;
  readonly shown: number;
  readonly total: number;
  readonly onPrevious: (() => void) | undefined;
  readonly onNext: (() => void) | undefined;
}

export const Pager = ({ first, shown, total, onPrevious, onNext }: PagerProps) => (
  <div style={{ marginTop: 'auto', display: 'flex', alignItems: 'center', gap: 12 }}>
    <span aria-live="polite" style={{ marginRight: 'auto', fontWeight: 700 }}>
      {shown > 0 ? `${number(first)} to ${number(first + shown - 1)} of ${number(total)}` : ''}
    </span>
    <button type="button" className={ui.lite} disabled={!onPrevious} onClick={onPrevious}>
      Previous
    </button>
    <button type="button" className={ui.lite} disabled={!onNext} onClick={onNext}>
      Next
    </button>
  </div>
);
