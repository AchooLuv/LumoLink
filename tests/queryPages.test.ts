import assert from "node:assert/strict";
import test from "node:test";
import { fetchLoadedPrefix } from "../src/queryPages.ts";

test("refreshes every loaded page and drops deleted tail entries", async () => {
  const rows = Array.from({ length: 700 }, (_, id) => id);
  const calls: Array<[number, number]> = [];
  const refreshed = await fetchLoadedPrefix(1200, 200, async (offset, limit) => {
    calls.push([offset, limit]);
    return { items: rows.slice(offset, offset + limit), total: rows.length };
  });

  assert.deepEqual(calls, [[0, 500], [500, 500]]);
  assert.equal(refreshed.total, 700);
  assert.deepEqual(refreshed.items, rows);
});

test("stops requesting pages after the filter changes during a refresh", async () => {
  let current = true;
  const calls: number[] = [];
  await fetchLoadedPrefix(1200, 200, async (offset, limit) => {
    calls.push(offset);
    current = false;
    return { items: Array.from({ length: limit }, (_, id) => id), total: 1200 };
  }, () => current);
  assert.deepEqual(calls, [0]);
});
