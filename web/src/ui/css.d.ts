import 'react';

declare module 'react' {
  interface CSSProperties {
    /** Our own variables, such as `--step`. */
    [name: `--${string}`]: string | number | undefined;
  }
}
