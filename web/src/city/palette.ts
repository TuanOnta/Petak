// Colours of the map. They are the same as in styles/tokens.css, but the engine has to mix them.

import type { Tone } from './iso';

export const NORMAL: Tone = { top: '#e4dfff', left: '#afa1f8', right: '#8e7deb', ink: '#4b2fe3' };
export const AFFECTED: Tone = { top: '#ffe96b', left: '#f5bf12', right: '#d29500', ink: '#6b4300' };
export const FAILED: Tone = { top: '#ff8a78', left: '#e8422f', right: '#bd2412', ink: '#ffffff' };
/** Not seen for a while. It is pale, and its label says so too. */
export const MISSING: Tone = { top: '#7b66f0', left: '#6450d8', right: '#5843c9', ink: '#e4deff' };

export type Ground = Omit<Tone, 'ink'>;
export const DISTRICT: Ground = { top: '#6b52f5', left: '#3720c0', right: '#2a17a0' };
export const DISTRICT_ON: Ground = { top: '#9c89ff', left: '#3720c0', right: '#2a17a0' };
export const DISTRICT_NOBODY: Ground = { top: '#8f2c6e', left: '#5e1748', right: '#4a1039' };

/** Lines that belong to no flow. */
export const PLAIN_LINE = '#ffffff';
const FLOWS = ['#5cf2b8', '#ff85cb', '#7fdbff', '#ffb27a'] as const;
export const flowColour = (colour: number): string => FLOWS[colour % FLOWS.length] ?? PLAIN_LINE;

/** What a line that is not part of the selection fades to. */
export const FADED = 0.22;
