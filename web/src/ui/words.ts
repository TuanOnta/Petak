// Numbers, dates, and names, the way people read them.

const NUMBER = new Intl.NumberFormat('en-US');
const TIME = new Intl.DateTimeFormat('en-GB', { hour: '2-digit', minute: '2-digit' });
const DAY = new Intl.DateTimeFormat('en-GB', { day: 'numeric', month: 'short', year: 'numeric' });

export const number = (n: number): string => NUMBER.format(n);

/** "1 pod", or "1,200 pods". */
export const count = (n: number, one: string, many = `${one}s`): string => `${number(n)} ${n === 1 ? one : many}`;

export const day = (time: string): string => DAY.format(new Date(time));

const startOfDay = (time: Date) => new Date(time.getFullYear(), time.getMonth(), time.getDate()).getTime();

/** "Today, 08:52", "Yesterday, 16:40", "3 days ago", or a date. */
export const when = (time: string, now = new Date()): string => {
  const then = new Date(time);
  const days = Math.round((startOfDay(now) - startOfDay(then)) / 86_400_000);
  if (days <= 0) return `Today, ${TIME.format(then)}`;
  if (days === 1) return `Yesterday, ${TIME.format(then)}`;
  return days < 7 ? `${days} days ago` : day(time);
};

const LONG_DAY = new Intl.DateTimeFormat('en-GB', { weekday: 'long', day: 'numeric', month: 'long' });

/** "08:52" */
export const clock = (time: string): string => TIME.format(new Date(time));

/** "25 Dec 2026, 08:52", for something that is read much later. */
export const stamp = (time: Date): string => `${DAY.format(time)}, ${TIME.format(time)}`;

/** "Today", "Yesterday", or "Saturday, 19 December". */
export const dayName = (time: string, now = new Date()): string => {
  const then = new Date(time);
  const days = Math.round((startOfDay(now) - startOfDay(then)) / 86_400_000);
  if (days <= 0) return 'Today';
  if (days === 1) return 'Yesterday';
  // Some versions of the date format leave the comma out.
  const [weekday, ...rest] = LONG_DAY.format(then).replace(',', '').split(' ');
  return `${weekday}, ${rest.join(' ')}`;
};

/** "08:52" when that was today, and the date otherwise. */
export const since = (time: string, now = new Date()): string =>
  startOfDay(now) === startOfDay(new Date(time)) ? TIME.format(new Date(time)) : day(time);

/** How long ago that was: "4 min", "2 hours", or "3 days". */
export const span = (time: string, now = new Date()): string => {
  const minutes = Math.max(0, Math.floor((now.getTime() - new Date(time).getTime()) / 60_000));
  if (minutes < 60) return `${minutes} min`;
  const hours = Math.floor(minutes / 60);
  return hours < 24 ? count(hours, 'hour') : count(Math.floor(hours / 24), 'day');
};

/** "just now", "4 min ago", "2 hours ago", or "3 days ago". */
export const ago = (time: string, now = new Date()): string =>
  now.getTime() - new Date(time).getTime() < 60_000 ? 'just now' : `${span(time, now)} ago`;

/** "a, b, and 4 more" */
export const few = (names: readonly string[], most: number, total = names.length): string =>
  total > most + 1 || names.length < total
    ? `${names.slice(0, most).join(', ')}, and ${number(total - Math.min(most, names.length))} more`
    : names.join(', ');

/** "a, b and c" */
export const and = (names: readonly string[]): string =>
  names.length > 1 ? `${names.slice(0, -1).join(', ')} and ${names[names.length - 1]}` : (names[0] ?? '');

const SMALL = ['no', 'one', 'two', 'three', 'four', 'five', 'six', 'seven', 'eight', 'nine', 'ten', 'eleven', 'twelve'];

/** The beginning of a long text. */
export const brief = (text: string, most: number): string => {
  const letters = [...text];
  return letters.length > most ? `${letters.slice(0, most).join('').trimEnd()}…` : text;
};

/** Small numbers read better as words. */
export const spelled = (n: number): string => SMALL[n] ?? number(n);

interface Placed {
  /** Where it is, when others have the same name. */
  readonly within?: string | null | undefined;
}

/** "payment", or "payment (Staging)" when others have the same name. */
export const fullName = ({ name, within }: Placed & { readonly name: string }): string =>
  within ? `${name} (${within})` : name;

/** "Deployment", or "Deployment in Staging" when others have the same name. */
export const kind = ({ typeName, within }: Placed & { readonly typeName: string }): string =>
  within ? `${typeName} in ${within}` : typeName;

/** "Deployment, Payment", for the small line below a name. */
export const kindAndOwner = (
  asset: Placed & { readonly typeName: string; readonly team?: { readonly name: string } | null | undefined },
): string => `${kind(asset)}, ${asset.team?.name ?? 'No owner'}`;

/** The name of a type inside a sentence: "load balancer", but "DNS zone", "StatefulSet", and "Kubernetes service". */
export const inside = (name: string): string =>
  /^(Kubernetes |[^ ]+[A-Z])/.test(name) ? name : name.charAt(0).toLowerCase() + name.slice(1);
