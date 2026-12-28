export function rowsInView<T extends { top: number; height: number }>(
  rows: readonly T[], top: number, bottom: number,
): T[] {
  // Rows are laid out in order and do not overlap.
  let first = 0;
  let end = rows.length;
  while (first < end) {
    const mid = first + Math.floor((end - first) / 2);
    const row = rows[mid];
    if (row.top + row.height < top) first = mid + 1;
    else end = mid;
  }
  end = first;
  while (end < rows.length && rows[end].top <= bottom) end++;
  return rows.slice(first, end);
}
