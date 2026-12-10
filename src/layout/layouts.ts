// The eight window layouts, as data.
//
// Every pane is one normalized rectangle {x, y, w, h} over the screen's
// usable area: 0 is the left/top edge, 1 is the right/bottom edge. The Rust
// tiling engine turns these into physical pixels; the UI only reads them to
// draw the thumbnails. This file does not duplicate the engine's gap math.

export type NormRect = { x: number; y: number; w: number; h: number };

export type Layout = {
  id: string;
  name: string;
  rects: NormRect[];
};

/** Space between two tiled windows, in pixels. Passed to the backend. */
export const GAP = 8;

const r = (x: number, y: number, w: number, h: number): NormRect => ({ x, y, w, h });

export const LAYOUTS: Layout[] = [
  {
    id: "2cols",
    name: "2 columns",
    rects: [r(0, 0, 0.5, 1), r(0.5, 0, 0.5, 1)],
  },
  {
    id: "3cols",
    name: "3 columns",
    rects: [
      r(0, 0, 1 / 3, 1),
      r(1 / 3, 0, 1 / 3, 1),
      r(2 / 3, 0, 1 / 3, 1),
    ],
  },
  {
    id: "left-stack-right-large",
    name: "Left stack + right large",
    rects: [r(0, 0, 0.4, 0.5), r(0, 0.5, 0.4, 0.5), r(0.4, 0, 0.6, 1)],
  },
  {
    id: "left-large-right-stack",
    name: "Left large + right stack",
    rects: [r(0, 0, 0.6, 1), r(0.6, 0, 0.4, 0.5), r(0.6, 0.5, 0.4, 0.5)],
  },
  {
    id: "grid-2x2",
    name: "2x2 grid",
    rects: [
      r(0, 0, 0.5, 0.5),
      r(0.5, 0, 0.5, 0.5),
      r(0, 0.5, 0.5, 0.5),
      r(0.5, 0.5, 0.5, 0.5),
    ],
  },
  {
    id: "top3-bottom1-wide",
    name: "3 top + 1 bottom",
    rects: [
      r(0, 0, 1 / 3, 0.5),
      r(1 / 3, 0, 1 / 3, 0.5),
      r(2 / 3, 0, 1 / 3, 0.5),
      r(0, 0.5, 1, 0.5),
    ],
  },
  {
    id: "top3-bottom1-left",
    name: "3 top + 1 bottom left",
    rects: [
      r(0, 0, 1 / 3, 0.5),
      r(1 / 3, 0, 1 / 3, 0.5),
      r(2 / 3, 0, 1 / 3, 0.5),
      r(0, 0.5, 1 / 3, 0.5),
    ],
  },
  {
    id: "4cols",
    name: "4 columns",
    rects: [
      r(0, 0, 0.25, 1),
      r(0.25, 0, 0.25, 1),
      r(0.5, 0, 0.25, 1),
      r(0.75, 0, 0.25, 1),
    ],
  },
];

export function layoutById(id: string | null): Layout | undefined {
  if (!id) return undefined;
  return LAYOUTS.find((layout) => layout.id === id);
}
