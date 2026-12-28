import assert from "node:assert/strict";
import test from "node:test";
import { rowsInView } from "../src/visibleRows.ts";

test("matches viewport filtering for variable row heights, gaps and endpoints", () => {
  let top = 0;
  const rows = Array.from({ length: 10_000 }, (_, i) => {
    const height = 1 + i % 5;
    const row = { top, height };
    top += height + 2;
    return row;
  });
  for (const [start, end] of [[-10, -1], [-3, 0], [1, 1], [2, 2], [3, 3], [8, 14], [37_421, 38_212], [top, top + 1]]) {
    assert.deepEqual(rowsInView(rows, start, end), rows.filter(row => row.top + row.height >= start && row.top <= end));
  }
  assert.deepEqual(rowsInView([], 0, 100), []);
});
