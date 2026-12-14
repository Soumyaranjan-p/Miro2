# 011 — Use tokens for the island row entrances and exits

- **Status**: DONE
- **Commit**: c35e9c7
- **Severity**: MEDIUM
- **Category**: Cohesion & tokens, Easing & duration
- **Estimated scope**: 1 file, 4 lines

## Problem

The expanded rows use the built-in `ease-out` in three places. Built-in
easings are too weak for deliberate motion. The repo already has strong
curves as tokens. Mismatched curves make the rows land differently from
the shell spring and from each other: transform uses the quint token,
opacity uses built-in `ease-out`, and exit uses built-in `ease-out`.

`src/styles/notch.css:188-204` - current:

```css
.island-row {
  transform: scale(0.9);
  transform-origin: 50% 0;
  opacity: 0;
  transition:
    transform var(--i-fade-fast) ease-out,
    opacity var(--i-fade-fast) ease-out;
}

.notch-root[data-phase="expanded"] .island-row {
  transform: scale(1);
  opacity: 1;
  transition:
    transform var(--i-row-duration) var(--ease-out-quint),
    opacity var(--i-row-duration) ease-out;
  transition-delay: calc(var(--row) * var(--i-stagger));
}
```

## Target

Same durations. Same stagger. Only the curves change:

```css
.island-row {
  transition:
    transform var(--i-fade-fast) var(--ease-out-quint),
    opacity var(--i-fade-fast) var(--ease-fade);
}

.notch-root[data-phase="expanded"] .island-row {
  transition:
    transform var(--i-row-duration) var(--ease-out-quint),
    opacity var(--i-row-duration) var(--ease-fade);
}
```

Why these two tokens:

- Transform is on-screen movement with a scale settle. The quint token
  (`cubic-bezier(0.22, 1, 0.36, 1)`) is the repo curve for this job.
- Opacity is a fade. `--ease-fade` (`cubic-bezier(0.4, 0, 0.2, 1)`) exists
  because the quint spends 76% of a fade in the first quarter and reads
  as a cut. Tokens.css comment at `src/styles/tokens.css:27-29` states
  this exact rule. Do not put opacity on `--ease-out-quint`.

## Repo conventions to follow

- `--ease-out-quint` and `--ease-fade` live in `src/styles/tokens.css:25-29`.
  They are imported once in `src/main.tsx:5`, so notch.css can use them.
- AUDIT.md section 2: entering and exiting use a strong ease-out token;
  built-in easings are too weak for deliberate motion.
- Exemplar: `.island-row` transform already uses `--ease-out-quint` on
  enter. This plan makes opacity and exit match that standard.

## Steps

1. `src/styles/notch.css` .island-row — replace both `ease-out` tokens with
   `var(--ease-out-quint)` for transform exit and `var(--ease-fade)` for
   opacity exit.
2. `.notch-root[data-phase="expanded"] .island-row` — replace the opacity
   `ease-out` with `var(--ease-fade)`. Leave transform as is.
3. Run `npm run build`.

## Boundaries

- Do NOT change durations (`--i-row-duration` 260ms, `--i-fade-fast` 100ms),
  delays (`--i-stagger` 50ms), scale values, or `transform-origin: 50% 0`.
- Do NOT touch layer fades (plan 009) or region timing (plan 010).
- Do NOT change other built-in `ease-out` uses elsewhere in notch.css
  (battery ring 600ms is rejected in plans README; leave it).
- If the excerpt does not match, STOP and report.

## Verification

- **Mechanical**: `npm run build` passes (tsc + vite), exit 0.
- **Feel check**: run `npm run tauri dev`, expand the island:
  - Rows arrive together with the growing shell. No row pops early and
    snaps late.
  - Fades are smooth, not cut-like.
  - Collapse: rows leave quickly and cleanly. No lingering ghost row.
  - DevTools Animations at 10% speed: transform and opacity curves match
    the token shapes in tokens.css.
- **Done when**: no built-in `ease-out` remains in `.island-row` rules and
  the timing is unchanged.
