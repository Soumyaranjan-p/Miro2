import { useState } from "react";

import { useModel } from "../../app/model";
import { formatLiters } from "../../app/format";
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

const clampGoal = (litres: number) =>
  Math.min(GOAL_MAX_L, Math.max(GOAL_MIN_L, litres));

/**
 * Water. Nothing about the goal is assumed: until the user saves one, the
 * page is the prompt. With a goal set, the ring shows today against it,
 * quick pours add, a custom amount lands exactly, undo takes back the last
 * pour, and the pencil reopens the prompt. Intake resets at local midnight
 * on the Rust side; the goal survives.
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
        <p className="t-body water-prompt-title">Set your daily water goal</p>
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
          <span className="t-body water-unit-l">L</span>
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
            : "Anything from 0.5 to 10 litres"}
        </p>
      </div>
    );
  }

  const today = water.todayMl;
  const ratio = Math.min(1, today / Math.max(1, goal));
  const reached = today >= goal;

  // The ring: one track, one arc, round caps.
  const radius = 26;
  const circumference = 2 * Math.PI * radius;

  return (
    <div className="page water-page">
      <div className="water-main">
        <div className="water-ring" aria-hidden="true">
          <svg viewBox="0 0 64 64">
            <circle cx="32" cy="32" r={radius} className="water-ring-track" />
            <circle
              cx="32"
              cy="32"
              r={radius}
              className="water-ring-fill"
              strokeDasharray={circumference}
              strokeDashoffset={circumference * (1 - ratio)}
            />
          </svg>
          <span className="water-ring-label t-label tnum">
            {Math.round(ratio * 100)}%
          </span>
        </div>

        <div className="water-stats">
          <p className="water-amount t-display tnum">
            {formatLiters(today)}
            <span className="water-unit"> / {formatLiters(goal)} L</span>
          </p>
          <p className="t-meta water-caption">
            {reached ? "Goal reached" : "Today"}
          </p>
        </div>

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
