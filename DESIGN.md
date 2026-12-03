# Miro — DESIGN.md

Visual authority for the Miro notch UI. Product truth lives in `PRODUCT.md`;
this file owns the durable visual decisions. Every pass of the redesign works
from it.

## Visual direction

**A quiet instrument on the top edge.** Miro sits at the notch: glanceable,
precise, and spatially honest. Composition is a two-zone arrangement — content
on the left, meta/actions on the right — inside one continuous surface. Nothing
shouts. The accent is used only for state that changes (playing, progress,
current round, water, completed tasks).

Use scene: a desktop user glances up for a second while working. Dark is the
default because the notch sits against a screen bezel; light is for bright rooms
and light wallpapers. Both are first-class.

## Color tokens

One accent family, tuned per theme for contrast. All other colors are the
surface and its foreground; no second hue.

| Token | Dark | Light | Use |
|---|---|---|---|
| `--ink` | `9 10 12` | `250 249 246` | surface base |
| `--paper` | `244 242 236` | `22 24 28` | foreground base |
| `--accent` | `199 242 132` | `98 148 48` | state, progress, current |
| `--text-primary` | paper / 96% | paper / 94% | titles, numbers |
| `--text-secondary` | paper / 70% | paper / 66% | supporting copy |
| `--text-tertiary` | paper / 48% | paper / 46% | meta, inactive |
| `--text-on-light` | `12 13 15` | `250 249 246` | type on filled pills |
| `--surface-raised` | paper / 6% | paper / 5% | tabs, icon wells |
| `--hairline` | paper / 7% | paper / 8% | quiet separators |

Never tint secondary text with neutral gray that is unrelated to the
foreground; derive it from `--paper`.

## Type — SF Pro, one source of truth

**SF Pro** is the app's only family. It is never bundled and never fetched
from a CDN: Apple's licence does not allow redistribution, so the
`--font-sans` / `--font-island` tokens name the installed family
(`"SF Pro Display"`, `"SF Pro Text"`, `"SF Pro"`) and fall through to Segoe UI
Variable on a machine that does not have it. No second family.
Sizes, weights,
leadings, and tracking exist once as `--type-*` tokens in `tokens.css` and are
consumed only through the `.t-*` classes — no component sets its own font
values.

| Step | Size | Weight | Leading | Tracking | Use |
|---|---|---|---|---|---|
| Display | 19px | 600 | 1.05 | -0.02em | timer, water amount, usage percent |
| Title | 15px | 600 | 1.2 | -0.015em | track title, glance percentages |
| Body | 12px | 450 | 1.35 | 0 | artist, rows, state copy |
| Label | 10px | 560 | 1.2 | 0.01em | meta, clock, buttons, captions |

`--type-meta-size` is retired; meta uses the Label step. Optical sizing is on.
Tabular numerals for every clock, timer, progress, and count.

## Spacing — 4/8 grid

Allowed steps: 4, 8, 12, 16, 24px. Shell padding is 12px horizontal / 9px top /
7px bottom. Tight groups use 4px; related groups use 8px; page zones use 12px;
the clock gutter is 44px. No ad-hoc pixel gaps.

## Radius and material

- Shell: 15px collapsed → 22px expanded, bottom corners only (fixed by the
  window contract).
- Artwork: 10px. Rows and wells: 6px. Buttons/pills: 999px.
- Tabs rail: 8px; active indicator: 6px.
- One surface, layered inside it: a base fill plus a raised interactive layer.
  Translucency and blur are material decisions for Pass 2, not decoration here.
- Depth comes from a rim and offset shadow on the raised layer; no hard offset
  blocks, no colored glow except the live-state dot.

## Rings — water and the timer

Water and Focus each lead with one ring: 68px / 6px stroke for intake, 96px /
5px stroke for the countdown, round caps, the number at the centre (percent in
the Title step, time in the Display step, tabular). The water arc is a spring
value, so a pour that lands mid-sweep continues from where the arc is; the
timer arc is painted from the clock itself with a 250 ms linear ease, because a
spring would fight a countdown. The goal is set in a card (raised fill, 14px
radius, inset hairline) that never shares the page with the ring.

## Icons

`lucide-react` only, at 13px in tabs and 14px in content, stroke width 1.8,
round caps, currentColor. No emoji, no Unicode glyph substitutes, no mixed
hand-drawn sets.

## Navigation — icon-only

The tab rail carries nine pages: Music, Widgets, Usage, Focus, Water, Shelf,
To-do, System, Settings. Tabs are icons only — the page name lives in the
accessible name and a tooltip that appears on hover (delayed 400 ms so a
sweep across the rail does not strobe) and instantly on keyboard focus. Tab
hit areas are 44px wide and fill the 22px rail; the notch's fixed 420×150
window caps the vertical hit area at the rail height. Hover styling sits
behind `@media (hover: hover)`.

## Widgets — the glance page

Two zones, divided by a hairline. Left: the session clock as a line (time ·
state · round dots) with water and the next task as digest rows beneath. Right:
the date (`Wed 2 Dec`, en-GB like the header) and the month as a fixed 6×7
grid, always six rows so the page never reflows between months. Today is the
only filled cell — the active tab's white pill, not the accent, which stays
reserved for live state. The month is a calendar, not an agenda: it needs no
provider, so it is true on every machine.

## AI usage — fuel gauges

An allowance is a tank, not a progress bar: it drains, so the page reads like
a car's gauge. Each agent gets a semicircle dial — dim track, sand value arc,
five ticks, a needle and hub, `E` and `F` in mono at the ends. Sand
(`--color-ai`) is the usage hue; amber (`--color-ai-alert`) appears only below
20% left, on the arc, the warning line and the reset note.

Urgent first: the emptiest tank leads at full size in the left zone, the rest
sit in a two-column grid of small dials behind a hairline. Nothing here has a
fixed pixel width: the notch is a hard 400×210 and this page is 368×146, so
the columns are `1.1fr 1fr` at every width (no breakpoint — a 480px rule
would fire forever at 400px), each SVG fills its grid cell and letterboxes
inside whatever box the layout gives it, and the type is a `clamp()` over the
page's own `cqw`, so the number stays prominent while the name and reset note
keep their line. A second row of small dials shrinks the dials instead of
scrolling, and past three of them the column stops pretending to be a dial
wall: the same gauges become a ranked list of 22px rows (arc, name, number),
five of which fill the 132px column with room to spare. The "Running low" line keeps its own row whether or not it is lit,
so nothing reflows. The arc and needle are the one place a CSS transition
(800ms) replaces a spring: a new level is an interpolation of a value that is
already settled, not something being thrown or grabbed.

## Transient states — overlays, never sections

Charging and Bluetooth headphones connect/disconnect play a short card inside
the notch and dismiss themselves (2.6-3 s). The layer is pointer-events: none,
enters from the top edge and exits along the same path with a faster exit, and
condenses to a single line when the notch is collapsed. They never appear in
navigation.

## States and scope

**Dark-only.** The island is a pure black instrument; there is no light or
system theme. Pages scoped inside it inherit the black world from the
`.notch-root` token override.

Four states, driven by the Rust phase machine (delays mirrored in
`src/notch/islandConfig.ts`): **Sliver** (160×4, r3, resting), **Collapsed**
(160×38, r16, ring · time · visualizer), **Expanded** (400×210, r30, header ·
pages · icon tabs), **Hidden** (fully off: fullscreen apps per setting, or
Ctrl+Alt+N). Hover intent 120 ms rises the sliver; leave walks
expanded → 300 ms → collapsed → 800 ms → sliver; click expands. Pages: Now
Playing (with lyrics), Widgets, AI Usage, Focus, Water, Shelf, To-do, System,
Settings — swipe, wheel, or tap the icon tabs. Window geometry lives in Rust;
Rust changes exist only to feed the UI. The name stays **Miro**; no Nusa
text, icons, or assets.
