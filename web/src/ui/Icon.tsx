/** Line drawings on a grid of 24 x 24 that are not asset types. */
const PATHS = {
  home: 'M4 11l8-7l8 7v9h-5v-6H9v6H4z',
  city: 'M12 3l9 5l-9 5l-9-5zM3 8v6l9 5l9-5V8M12 13v6',
  routes:
    'M6 19a2.5 2.5 0 1 0 0-.01M18 5a2.5 2.5 0 1 0 0-.01M8.500 19H15a3.500 3.500 0 0 0 0-7H9a3.500 3.500 0 0 1 0-7h6.500',
  nobody: 'M12 11a4 4 0 1 0 0-8a4 4 0 0 0 0 8M4 21c0-9 16-9 16 0M19 8v4M19 15h.01',
  plus: 'M12 5v14M5 12h14',
  search: 'M17.5 11a6.5 6.5 0 1 1-13 0a6.5 6.5 0 0 1 13 0M16 16l4 4',
  back: 'M14 6l-6 6l6 6',
  down: 'M7 10l5 5l5-5',
  up: 'M7 14l5-5l5 5',
  swap: 'M8 20V5M4 9l4-4l4 4M16 4v15M12 15l4 4l4-4',
  team: 'M12 3l9 5l-9 5l-9-5zM3 8v6l9 5l9-5V8',
  person: 'M12 11a4 4 0 1 0 0-8a4 4 0 0 0 0 8M4 21c0-9 16-9 16 0',
  close: 'M6 6l12 12M18 6L6 18',
  file: 'M6 3h8l4 4v14H6zM14 3v4h4M9 13h6M9 17h6',
  book: 'M12 6.500c-2-1.500-5-2-8-1.500v13c3-.5 6 0 8 1.500c2-1.500 5-2 8-1.500V5c-3-.5-6 0-8 1.500M12 6.500v13',
  picture: 'M4 6h16v13H4zM4 16l5-5l4 4l2.500-2.500L20 17M15.500 9.500h.01',
  layers: 'M12 4l8 4l-8 4l-8-4zM4 12l8 4l8-4M4 16l8 4l8-4',
  clock: 'M12 21a9 9 0 1 0 0-18a9 9 0 0 0 0 18M12 7v5l3.500 2',
} as const;

export type IconName = keyof typeof PATHS;

export const Icon = ({
  name,
  path,
  size = 20,
  weight = 2,
  colour,
}: {
  name?: IconName;
  path?: string;
  size?: number;
  weight?: number;
  colour?: string;
}) => (
  <svg
    aria-hidden="true"
    width={size}
    height={size}
    viewBox="0 0 24 24"
    fill="none"
    stroke={colour ?? 'currentColor'}
    strokeWidth={weight}
    strokeLinecap="round"
    strokeLinejoin="round"
    style={{ flex: 'none' }}
  >
    <path d={path ?? (name ? PATHS[name] : '')} />
  </svg>
);
