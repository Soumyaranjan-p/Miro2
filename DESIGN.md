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
| Display | 19px | 600 | 1.05 | -0.02em | water amount, usage percent |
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

## Rings — water

Water leads with one ring: 68px / 6px stroke for intake, round caps, the
percentage at the centre in the Title step, tabular. The arc is a spring value,
so a pour that lands mid-sweep continues from where the arc is. The goal is set
in a card (raised fill, 14px radius, inset hairline) that never shares the page
with the ring.

## Focus — the timer is the page

No ring, no dial, no progress bar: the countdown is the whole surface, and it
is the one number allowed above the type scale — 40px / 300, tabular, -0.03em.
Everything else on the page is the Label step, in the island's three colours
(off-white, gray, one raised slot); hover and press are opacity steps, and the
accent never appears. The header stands down and the tab rail floats, so the
number has nothing beside it. State and today's count share one line under the
clock. One 28px control row holds the length picker and the session keys at the
same height and radius; the picker disables while a session is live, because a
length picked mid-session only applies to the next one, and `End` names the verb
the old `↺` key hid behind two.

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
`E` and `F` in mono at the ends, and no needle: the number sits inside the
dial, and a needle sweeping 180° would strike through it at mid values. Sand
(`--color-ai`) is the usage hue; amber (`--color-ai-alert`) appears only below
20% left, on the arc, the warning line and the reset note.

Urgent first: the emptiest tank leads as one dial in the left zone, with its
percentage inside the belly of the arc — a gauge, not a number stacked under
a gauge — and the warning line sits above it in a slot that is always there
but only filled when the tank is nearly dry. The rest are ranked rows behind
a hairline: a 20px arc, the agent, the percentage and its reset, 22px each,
so one agent reads as a line rather than a lonely thumbnail and five fill the
column. Nothing scales with the page: the notch is fixed at 420×190, the
columns are `1.1fr 1fr`, the dial fills its height and the four type steps do
the rest; a single provider takes the page whole. The arc is the one place a
CSS transition (800ms) replaces a spring: a new level is an interpolation of
a value that is already settled, not something thrown.

## Shelf — a drop tray, not a dropzone

The empty shelf is a glyph and a sentence on the island's black: no dashed
rectangle, no permanent border. A drag brings the page's one accent — a 1px
ring and a green glyph — and it leaves with the drag. Filled, the shelf is a
single-column list of 24px rows: the icon, the name leading and ellipsised,
the size at the right, and a remove key that appears only on the row under the
pointer or focus, so the shelf never puts a control on top of a filename. A
file that moved away keeps its row, dimmed, reading `Missing`.

## Settings — only what changes something

Two groups, one 22px row height: the notch machine's session prefs, and the agents the Usage page shows. Auto-hide is the same white-slot segmented track the timer uses for lengths; switches are 30×17 so they can be hit without aiming; usage is a row of name chips — filled when the agent is shown, hairline when hidden — one press target each, instead of a switch per agent with a stray initial beside it.

Every agent Miro knows about is listed, installed or not, as six 14px rows three across the full width: a state dot, the name, and what Miro can do with it (`Connected`, `Installed`, `Not installed`, `Limited`, `Unsupported`). The list spans both columns because a name and a state do not both fit in half of a 420px notch; as 22px pills in that half column the last three rows fell under the notch's bottom edge and looked missing. The whole page is sized to the 126px page area, with a scroll as a safety net for larger font metrics rather than as the normal case. The Ctrl+Alt+N shortcut lost its footnote row to the agent list — six rows and the chips fill the page — and lives in the README instead. Rows that only held local state (Minimal notch, Clock & date) are gone: a switch that changes nothing is worse than no switch.

## Transient states — overlays, never sections

Charging, Bluetooth headphones connect/disconnect, and Wi-Fi joining play a
short card inside the notch and dismiss themselves (2.6-3 s); the Wi-Fi card
leads with the joined network's name and reads `Wi-Fi Connected` beneath it.
A Wi-Fi join also rises the resting notch to the pill, because the card is
drawn inside the window and the sliver has no room for it. A join is the one moment that
earns the accent, and it earns it as a signal rather than a glow: the glyph
fills upward from the dot as the rings lock on, and one accent dot lands in
the card's trailing meta slot. A leave is the same card, quieter: neutral
well, the off glyph settling down into the frame, the same dot left as a
hairline ring, and the last known network name under it. Copy follows the
well by 60 ms so each card reads as one gesture; reduced motion keeps the
cross-fade and drops the rest. No colored halo on either card: the accent
stays on the well and the dot.
The layer is pointer-events: none, enters from the top edge and exits along
the same path with a faster exit, and condenses to a single line when the
notch is collapsed. They never appear in navigation.

A volume change is the one transient that answers a gesture rather than an
event: the same ink plate as every floating card holds a speaker icon, twelve
level segments and the number, rises from the top edge, and stays 1.5 s after
the last change. The number is the card's one focal point, so it takes the
Title step while the segments stay a scale: a 5 to 11 px ramp, not a spectrum.
It is mounted once and only fades in, so a drag writes the same segments
instead of stacking cards; a new level settles by a pixel, the segments and a
small caret animate from the live level, and reduced motion keeps the fade and
drops the rest.

A system volume change (keyboard keys, the Windows volume flyout) counts even
when the mouse is away: the audio thread reports every change, and the notch
rises from the 4 px sliver to the collapsed pill for 2 s so the card has a
window to live in. There the card centres itself, drops the segments and the
caret, and the clock steps aside — two readings never stack. Fullscreen hiding
still wins; the notch never rises over a video, and the first level read at
launch is the machine's state, not an event.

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
