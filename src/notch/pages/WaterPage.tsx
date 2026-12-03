import { useState, type CSSProperties } from "react";

import { useModel } from "../../app/model";
import { formatLiters } from "../../app/format";
import { springPresets } from "../../motion/spring";
import { useVarSpring } from "../../motion/useSpring";
import { Button } from "../../stageshow-kit/controls/Button";
import {
  CloseIcon,
  PencilIcon,
  PlusIcon,
  UndoIcon,
} from "../../ui/icons";
import { TextField } from "../../ui/kit";

const GOAL_MIN_L = 0.5;
const GOAL_MAX_L = 10;

/** Ring geometry: 68px box, r31, 6px stroke. */
const RING_RADIUS = 31;
const RING_CIRCUMFERENCE = 2 * Math.PI * RING_RADIUS;

const clampGoal = (litres: number) =>
  Math.min(GOAL_MAX_L, Math.max(GOAL_MIN_L, litres));

/**
 * Water. Nothing about the goal is assumed: until the user saves one, the
 * page is the prompt, set as a quiet card in the middle of the notch. With a
 * goal set, the ring carries today against it — §4, a spring owns the arc, so
 * a pour that arrives mid-sweep re-targets from the live value instead of
 * snapping — the quick pours add, a custom amount lands exactly, undo takes
 * back the last pour, and the pencil reopens the card. Intake resets at local
 * midnight on the Rust side; the goal survives.
 *
 * The goal field deliberately does not autofocus: every page mounts inside
 * the collapsed notch, so a hidden field taking DOM focus would hold the
 * notch open and steal the keyboard from whatever is underneath.
 */
export function WaterPage() {
  const { snapshot, setWaterGoal, drink, undoDrink, setTyping } = useModel();
  const water = snapshot.water;

  const [editing, setEditing] = useState(water.goalMl === null);
  const [goalDraft, setGoalDraft] = useState("");
  const [goalError, setGoalError] = useState(false);
  const [customDraft, setCustomDraft] = useState("");

  const goal = water.goalMl;
  const hasGoal = goal !== null;
  const today = water.todayMl;
  const ratio = hasGoal ? Math.min(1, today / Math.max(1, goal)) : 0;
  const percent = Math.round(ratio * 100);

  // Hooks run on every render, before either face returns: the ring keeps its
  // spring across the prompt ↔ ring switch.
  const bindRing = useVarSpring(
    ratio,
    springPresets.ui,
    "--water-p",
    (value) => value.toFixed(4),
    ratio,
  );

  const saveGoal = () => {
    const parsed = Number.parseFloat(goalDraft.replace(",", "."));
    if (Number.isNaN(parsed) || parsed < GOAL_MIN_L || parsed > GOAL_MAX_L) {
      setGoalError(true);
      return;
    }
    setWaterGoal(clampGoal(parsed));
    setGoalError(false);
    setGoalDraft("");
    setEditing(false);
  };

  const addCustom = () => {
    const parsed = Number.parseInt(customDraft, 10);
    if (Number.isNaN(parsed) || parsed <= 0) return;
    drink(Math.min(2000, parsed));
    setCustomDraft("");
  };

  if (!hasGoal || editing) {
    return (
      <div className="page water-prompt">
        <p className="t-title water-prompt-title">Daily water goal</p>
        <div className="water-prompt-row">
          <TextField
            width={96}
            aria-label="Daily water goal in litres"
            placeholder="2.0"
            inputMode="decimal"
            value={goalDraft}
            data-error={goalError || undefined}
            onChange={(event) => {
              setGoalDraft(event.target.value);
              setGoalError(false);
            }}
            onFocus={() => setTyping(true)}
            onBlur={() => setTyping(false)}
            onSubmitValue={saveGoal}
          />
          <span className="t-body water-unit-l">litres</span>
          <Button variant="primary" size="small" onClick={saveGoal}>
            Save
          </Button>
          {hasGoal && (
            <button
              type="button"
              className="water-icon-button"
              aria-label="Keep the current goal"
              tabIndex={-1}
              onClick={() => {
                setEditing(false);
                setGoalDraft("");
              }}
            >
              <CloseIcon />
            </button>
          )}
        </div>
        <p className="t-label water-prompt-hint">
          {goalError
            ? `Between ${GOAL_MIN_L} and ${GOAL_MAX_L} litres`
            : "Anything from 0.5 to 10 litres. Enter saves."}
        </p>
      </div>
    );
  }

  const reached = today >= goal;
  const left = Math.max(0, goal - today);

  return (
    <div className="page water-page">
      <div className="water-main">
        <div
          className="water-ring"
          ref={bindRing}
          style={{ "--water-circ": `${RING_CIRCUMFERENCE}px` } as CSSProperties}
          data-reached={reached ? "true" : undefined}
        >
          <svg viewBox="0 0 72 72" aria-hidden="true">
            <circle cx="36" cy="36" r={RING_RADIUS} className="water-ring-track" />
            <circle cx="36" cy="36" r={RING_RADIUS} className="water-ring-fill" />
          </svg>
          <span className="water-ring-label t-title tnum">{percent}%</span>
        </div>

        <div className="water-stats">
          <p className="water-amount t-display tnum">
            {formatLiters(today)}
            <span className="water-unit"> / {formatLiters(goal)} L</span>
          </p>
          <p className="t-label water-caption">
            {reached
              ? "Goal reached"
              : `${formatLiters(left)} L to go`}
          </p>
        </div>

        <div className="water-keys">
          <button
            type="button"
            className="water-icon-button"
            aria-label="Edit goal"
            onClick={() => {
              setGoalDraft((goal / 1000).toFixed(1));
              setEditing(true);
            }}
          >
            <PencilIcon />
          </button>
          <button
            type="button"
            className="water-icon-button"
            aria-label="Undo last pour"
            disabled={water.entries.length === 0}
            onClick={undoDrink}
          >
            <UndoIcon />
          </button>
        </div>
      </div>

      <div className="water-actions">
        <Button size="small" variant="tertiary" onClick={() => drink(250)}>
          +250 ml
        </Button>
        <Button size="small" variant="tertiary" onClick={() => drink(500)}>
          +500 ml
        </Button>
        <Button size="small" variant="tertiary" onClick={() => drink(water.bottleMl)}>
          +{water.bottleMl} bottle
        </Button>
        <TextField
          className="water-custom"
          width={64}
          aria-label="Custom amount in millilitres"
          placeholder="ml"
          inputMode="numeric"
          value={customDraft}
          onChange={(event) => setCustomDraft(event.target.value.replace(/[^\d]/g, ""))}
          onFocus={() => setTyping(true)}
          onBlur={() => setTyping(false)}
          onSubmitValue={addCustom}
        />
        <button
          type="button"
          className="water-icon-button"
          aria-label="Add custom amount"
          tabIndex={-1}
          onClick={addCustom}
        >
          <PlusIcon />
        </button>
      </div>
    </div>
  );
}
