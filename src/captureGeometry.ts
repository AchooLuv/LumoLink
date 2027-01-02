export interface Point {
  x: number;
  y: number;
}
export interface CaptureRect {
  x: number;
  y: number;
  width: number;
  height: number;
}
export function rectBetween(a: Point, b: Point): CaptureRect {
  return {
    x: Math.min(a.x, b.x),
    y: Math.min(a.y, b.y),
    width: Math.abs(a.x - b.x),
    height: Math.abs(a.y - b.y),
  };
}
export function clampRect(
  rect: CaptureRect,
  width: number,
  height: number,
): CaptureRect {
  const x = Math.max(0, Math.min(width, rect.x)),
    y = Math.max(0, Math.min(height, rect.y));
  return {
    x,
    y,
    width: Math.max(0, Math.min(width, rect.x + rect.width) - x),
    height: Math.max(0, Math.min(height, rect.y + rect.height) - y),
  };
}
export function contains(rect: CaptureRect, point: Point): boolean {
  return (
    point.x >= rect.x &&
    point.y >= rect.y &&
    point.x <= rect.x + rect.width &&
    point.y <= rect.y + rect.height
  );
}
export function moveRect(
  rect: CaptureRect,
  dx: number,
  dy: number,
  width: number,
  height: number,
): CaptureRect {
  return {
    ...rect,
    x: Math.max(0, Math.min(width - rect.width, rect.x + dx)),
    y: Math.max(0, Math.min(height - rect.height, rect.y + dy)),
  };
}
export function resizeRect(
  rect: CaptureRect,
  handle: string,
  point: Point,
  width: number,
  height: number,
): CaptureRect {
  const a = {
    x: handle.includes("w") ? point.x : rect.x,
    y: handle.includes("n") ? point.y : rect.y,
  };
  const b = {
    x: handle.includes("e") ? point.x : rect.x + rect.width,
    y: handle.includes("s") ? point.y : rect.y + rect.height,
  };
  return clampRect(rectBetween(a, b), width, height);
}
