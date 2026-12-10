// Checks the layout data itself: every pane stays inside 0..1 and no two
// panes in one layout overlap. Run with `npm run test:layouts`.
import assert from "node:assert/strict";
import test from "node:test";

import { LAYOUTS, type NormRect } from "../src/layout/layouts.ts";

const EPS = 1e-9;

function area(rect: NormRect): number {
  return rect.w * rect.h;
}

function overlap(a: NormRect, b: NormRect): number {
  const w = Math.min(a.x + a.w, b.x + b.w) - Math.max(a.x, b.x);
  const h = Math.min(a.y + a.h, b.y + b.h) - Math.max(a.y, b.y);
  return w > EPS && h > EPS ? w * h : 0;
}

test("there are eight layouts with unique ids and names", () => {
  assert.equal(LAYOUTS.length, 8);
  assert.equal(new Set(LAYOUTS.map((l) => l.id)).size, 8);
  assert.equal(new Set(LAYOUTS.map((l) => l.name)).size, 8);
});

test("every rect stays within 0..1", () => {
  for (const layout of LAYOUTS) {
    assert.ok(layout.rects.length > 0, `${layout.id} has no panes`);
    for (const [index, rect] of layout.rects.entries()) {
      for (const key of ["x", "y", "w", "h"] as const) {
        assert.ok(
          rect[key] >= 0 && rect[key] <= 1,
          `${layout.id} pane ${index} ${key}=${rect[key]} is outside 0..1`,
        );
      }
      assert.ok(
        rect.x + rect.w <= 1 + EPS,
        `${layout.id} pane ${index} runs past the right edge`,
      );
      assert.ok(
        rect.y + rect.h <= 1 + EPS,
        `${layout.id} pane ${index} runs past the bottom edge`,
      );
      assert.ok(area(rect) > 0, `${layout.id} pane ${index} has no area`);
    }
  }
});

test("no two panes in a layout overlap", () => {
  for (const layout of LAYOUTS) {
    for (let i = 0; i < layout.rects.length; i++) {
      for (let j = i + 1; j < layout.rects.length; j++) {
        const shared = overlap(layout.rects[i], layout.rects[j]);
        assert.equal(
          shared,
          0,
          `${layout.id} panes ${i} and ${j} overlap by ${shared}`,
        );
      }
    }
  }
});

test("the eight shapes match the requested slot counts", () => {
  assert.deepEqual(
    LAYOUTS.map((l) => l.rects.length),
    [2, 3, 3, 3, 4, 4, 4, 4],
  );
});
