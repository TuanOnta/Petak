// Decides which lines may run backwards. Only lines inside a loop ever do.

/** Groups that can all reach each other get the same number. */
const loops = (size: number, next: readonly (readonly number[])[]): Int32Array => {
  const index = new Int32Array(size).fill(-1);
  const low = new Int32Array(size);
  const group = new Int32Array(size).fill(-1);
  const stack: number[] = [];
  let count = 0;
  let groups = 0;
  for (let start = 0; start < size; start++) {
    if (index[start] !== -1) continue;
    const work: { node: number; at: number }[] = [{ node: start, at: 0 }];
    while (work.length > 0) {
      const top = work[work.length - 1];
      if (!top) break;
      const { node } = top;
      if (top.at === 0) {
        index[node] = low[node] = count++;
        stack.push(node);
      }
      const child = next[node]?.[top.at];
      top.at++;
      if (child !== undefined) {
        if (index[child] === -1) work.push({ node: child, at: 0 });
        else if (group[child] === -1) low[node] = Math.min(low[node] ?? 0, index[child] ?? 0);
        continue;
      }
      if (low[node] === index[node]) {
        for (let member = stack.pop(); member !== undefined; member = stack.pop()) {
          group[member] = groups;
          if (member === node) break;
        }
        groups++;
      }
      work.pop();
      const parent = work[work.length - 1];
      if (parent) low[parent.node] = Math.min(low[parent.node] ?? 0, low[node] ?? 0);
    }
  }
  return group;
};

/**
 * For every edge: true when it may run backwards. Without these edges there is no loop, and there are few of
 * them. An edge that is not part of a loop is never one of them.
 */
export const backwards = (size: number, from: readonly number[], to: readonly number[]): boolean[] => {
  const next: number[][] = Array.from({ length: size }, () => []);
  from.forEach((a, i) => {
    next[a]?.push(to[i] ?? a);
  });
  const group = loops(size, next);
  const inside = from.map((a, i) => group[a] === group[to[i] ?? a]);

  // Inside a loop, put groups that call a lot first and groups that are called a lot last.
  const left = new Set<number>();
  const out = new Int32Array(size);
  const inc = new Int32Array(size);
  from.forEach((a, i) => {
    const b = to[i] ?? a;
    if (!inside[i]) return;
    left.add(a);
    left.add(b);
    out[a] = (out[a] ?? 0) + 1;
    inc[b] = (inc[b] ?? 0) + 1;
  });
  const place = new Int32Array(size);
  let first = 0;
  let last = size;
  const take = (node: number, at: number) => {
    place[node] = at;
    left.delete(node);
    from.forEach((a, i) => {
      const b = to[i] ?? a;
      if (!inside[i]) return;
      if (a === node) inc[b] = (inc[b] ?? 0) - 1;
      if (b === node) out[a] = (out[a] ?? 0) - 1;
    });
  };
  while (left.size > 0) {
    const nodes = [...left].sort((a, b) => a - b);
    const sink = nodes.find((node) => out[node] === 0);
    if (sink !== undefined) {
      take(sink, last--);
      continue;
    }
    const best = nodes.reduce((a, b) => ((out[b] ?? 0) - (inc[b] ?? 0) > (out[a] ?? 0) - (inc[a] ?? 0) ? b : a));
    take(best, first++);
  }
  return from.map((a, i) => inside[i] === true && (place[a] ?? 0) >= (place[to[i] ?? a] ?? 0));
};
