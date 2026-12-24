// What the address can hold. Everything in it is plain text, so a link always means the same.

/** Keeps only the known texts of an address, and drops empty ones. */
export const texts =
  <K extends string>(...keys: readonly K[]) =>
  (raw: Record<string, unknown>): { [key in K]?: string } => {
    const known: { [key in K]?: string } = {};
    for (const key of keys) {
      const value = raw[key];
      if (typeof value === 'string' && value !== '') known[key] = value;
    }
    return known;
  };

export const readAddress = (text: string): Record<string, unknown> => Object.fromEntries(new URLSearchParams(text));

export const writeAddress = (values: Record<string, unknown>): string => {
  const text = new URLSearchParams();
  for (const [key, value] of Object.entries(values))
    if (typeof value === 'string' && value !== '') text.set(key, value);
  const written = text.toString();
  return written ? `?${written}` : '';
};
