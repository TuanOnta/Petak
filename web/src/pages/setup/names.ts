/** Two files can have the same name, but two sources cannot. "servers" becomes "servers (2)". */
export const freeName = (wanted: string, taken: readonly string[]): string => {
  const name = wanted.trim().slice(0, 74) || 'Servers';
  if (!taken.includes(name)) return name;
  let turn = 2;
  while (taken.includes(`${name} (${turn})`)) turn++;
  return `${name} (${turn})`;
};
