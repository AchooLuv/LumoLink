import { strict as assert } from "node:assert";
import { test } from "node:test";
import {
  clampRect,
  contains,
  moveRect,
  rectBetween,
  resizeRect,
} from "../src/captureGeometry.ts";

test("reverse drag produces a positive selection", () => {
  assert.deepEqual(rectBetween({ x: 800, y: 600 }, { x: 100, y: 80 }), {
    x: 100,
    y: 80,
    width: 700,
    height: 520,
  });
});
test("window at a negative monitor coordinate is clipped to the virtual desktop", () => {
  assert.deepEqual(
    clampRect({ x: -12, y: -8, width: 900, height: 700 }, 1920, 1080),
    { x: 0, y: 0, width: 888, height: 692 },
  );
  assert.deepEqual(
    clampRect({ x: 1800, y: 1000, width: 500, height: 300 }, 1920, 1080),
    { x: 1800, y: 1000, width: 120, height: 80 },
  );
});
test("moving cannot carry the selection outside the captured desktop", () => {
  const r = { x: 40, y: 20, width: 200, height: 100 };
  assert.deepEqual(moveRect(r, -100, 2000, 1920, 1080), {
    x: 0,
    y: 980,
    width: 200,
    height: 100,
  });
});
test("resize handles support crossing their opposite edge", () => {
  const r = { x: 100, y: 100, width: 200, height: 150 };
  assert.deepEqual(resizeRect(r, "nw", { x: 400, y: 300 }, 1920, 1080), {
    x: 300,
    y: 250,
    width: 100,
    height: 50,
  });
  assert.deepEqual(resizeRect(r, "e", { x: 2000, y: 120 }, 1920, 1080), {
    x: 100,
    y: 100,
    width: 1820,
    height: 150,
  });
  assert(contains(r, { x: 200, y: 150 }));
  assert(!contains(r, { x: 99, y: 150 }));
});
