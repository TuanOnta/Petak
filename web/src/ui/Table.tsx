// Pages of a list.

import { type ReactNode, useEffect, useState } from 'react';
import { Icon } from './Icon';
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

/** All rows of a list as a file, not only the ones on the page. */
interface DownloadProps {
  readonly list: string;
  readonly assets?: string;
  readonly team?: string;
  readonly q?: string;
  readonly from?: string;
  readonly to?: string;
}

export const DownloadList = ({ list, ...only }: DownloadProps) => {
  const query = new URLSearchParams(Object.entries(only).filter(([, value]) => value)).toString();
  return (
    <a href={`/api/export/${list}${query ? `?${query}` : ''}`} download className={ui.text} style={{ fontWeight: 700 }}>
      <Icon name="file" />
      Download as CSV
    </a>
  );
};

interface PagerProps {
  readonly first: number;
  readonly shown: number;
  readonly total: number;
  /** Something next to the buttons, such as a download. */
  readonly children?: ReactNode;
  readonly onPrevious: (() => void) | undefined;
  readonly onNext: (() => void) | undefined;
}

export const Pager = ({ first, shown, total, children, onPrevious, onNext }: PagerProps) => (
  <div style={{ marginTop: 'auto', display: 'flex', alignItems: 'center', gap: 12 }}>
    <span aria-live="polite" style={{ marginRight: 'auto', fontWeight: 700 }}>
      {shown > 0 ? `${number(first)} to ${number(first + shown - 1)} of ${number(total)}` : ''}
    </span>
    {children}
    <button type="button" className={ui.lite} disabled={!onPrevious} onClick={onPrevious}>
      Previous
    </button>
    <button type="button" className={ui.lite} disabled={!onNext} onClick={onNext}>
      Next
    </button>
  </div>
);
