export function abbreviateCueIds(ids: string[]): Map<string, string> {
  const sorted = [...ids].sort();
  const result = new Map<string, string>();
  const commonLength = (left: string, right: string): number => {
    const a = Array.from(left);
    const b = Array.from(right);
    let index = 0;
    while (index < a.length && index < b.length && a[index] === b[index]) index++;
    return index;
  };
  for (let index = 0; index < sorted.length; index++) {
    const id = sorted[index];
    const previous = index ? commonLength(id, sorted[index - 1]) : 0;
    const next = index + 1 < sorted.length ? commonLength(id, sorted[index + 1]) : 0;
    result.set(id, Array.from(id).slice(0, Math.max(7, previous + 1, next + 1)).join(""));
  }
  return result;
}
