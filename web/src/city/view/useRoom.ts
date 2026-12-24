import { type RefObject, useLayoutEffect, useRef, useState } from 'react';

/** The size of an element, for a picture that fits into it. */
export const useRoom = <T extends HTMLElement>(): [
  RefObject<T | null>,
  { width: number; height: number } | undefined,
] => {
  const element = useRef<T>(null);
  const [room, setRoom] = useState<{ width: number; height: number }>();
  useLayoutEffect(() => {
    const node = element.current;
    if (!node) return;
    const look = () => {
      const { clientWidth: width, clientHeight: height } = node;
      setRoom((old) => (old?.width === width && old.height === height ? old : { width, height }));
    };
    look();
    const observer = new ResizeObserver(look);
    observer.observe(node);
    return () => observer.disconnect();
  }, []);
  return [element, room];
};
