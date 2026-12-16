import { useEffect, useState } from "react";

import { useModel } from "../../app/model";
import { CloseIcon, WaterIcon } from "../../ui/icons";
import { TextField } from "../../ui/kit";
import { WaterTab } from "./WaterTab";

const GOAL_MIN_L = 0.5;
const GOAL_MAX_L = 10;
/** The tab's default grid — the prompt previews the goal against it. */
const PREVIEW_GLASSES = 10;

const clampGoal = (litres: number) =>
  Math.min(GOAL_MAX_L, Math.max(GOAL_MIN_L, litres));

/**
 * Water. Nothing about the goal is assumed: until the user saves one, the
 * page is the prompt, set as a quiet card in the middle of the notch. With a
 * goal set, the tab carries today against it — the glasses pour one at a
 * time, the day strip marks when each landed, undo takes back the last
 * pour, and the pencil reopens the card. Intake resets at local midnight on
 * the Rust side; the goal survives.
 *
 * The goal field deliberately does not autofocus: every page mounts inside
 * the collapsed notch, so a hidden field taking DOM focus would hold the
 * notch open and steal the keyboard from whatever is underneath.
 */
export function WaterPage() {
  const { snapshot, setWaterGoal, setTyping } = useModel();
  const water = snapshot.water;

  const [editing, setEditing] = useState(water.goalMl === null);
  const [goalDraft, setGoalDraft] = useState("");
  const [goalError, setGoalError] = useState(false);

  const goal = water.goalMl;

  /* Saving unmounts the focused field and switching pages can unmount this
     one; neither fires blur, so release the typing hold explicitly. */
  useEffect(() => () => setTyping(false, "water-unmount"), [setTyping]);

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
    setTyping(false, "water-save");
  };

  if (goal === null || editing) {
    // Live preview: the draft goal split across the tab's glass grid, filled
    // by what has already been drunk today.
    const draftLitres = Number.parseFloat(goalDraft.replace(",", "."));
    const draftGoalMl =
      Number.isNaN(draftLitres) || draftLitres <= 0 ? null : draftLitres * 1000;
    const previewFilled =
      draftGoalMl === null
        ? 0
        : Math.min(
            PREVIEW_GLASSES,
            Math.floor(water.todayMl / (draftGoalMl / PREVIEW_GLASSES)),
          );

    return (
      <div className="page water-prompt">
        <div className="flex items-center gap-1.5">
          <WaterIcon size={12} className="text-water" />
          <p className="t-title water-prompt-title">Daily water goal</p>
        </div>
        <div className="water-prompt-row">
          <TextField
            width={96}
            aria-label="Daily water goal in litres"
            placeholder="2.0"
            inputMode="decimal"
            value={goalDraft}
            data-error={goalError || undefined}
            className="[&_.miro-field-input]:font-mono [&_.miro-field-input]:text-water"
            onChange={(event) => {
              setGoalDraft(event.target.value);
              setGoalError(false);
            }}
            onFocus={() => setTyping(true, "water-goal")}
            onBlur={() => setTyping(false, "water-goal")}
            onSubmitValue={saveGoal}
          />
          <span className="water-unit-l font-mono text-[10px]">litres</span>
          <button
            type="button"
            onClick={saveGoal}
            className="flex h-6 items-center rounded-full bg-water px-3 text-[11px] font-semibold text-[#0b1117]"
          >
            Save
          </button>
          {goal !== null && (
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
        {draftGoalMl !== null && (
          <div
            className="flex items-end justify-center gap-1"
            aria-hidden="true"
          >
            {Array.from({ length: PREVIEW_GLASSES }, (_, i) => (
              <span
                key={i}
                className="relative h-[13px] w-[10px] overflow-hidden rounded-t-[3px] rounded-b-[5px] border border-water-glass"
              >
                <span
                  className="absolute inset-0 origin-bottom bg-water transition-transform duration-300 ease-[var(--ease-out-quint)] motion-reduce:transition-none"
                  style={{ transform: `scaleY(${i < previewFilled ? 0.78 : 0})` }}
                />
              </span>
            ))}
          </div>
        )}
        <p
          className={`t-label water-prompt-hint font-mono ${
            goalError ? "text-[rgb(var(--danger))]" : ""
          }`}
        >
          {goalError
            ? `Between ${GOAL_MIN_L} and ${GOAL_MAX_L} litres`
            : "Anything from 0.5 to 10 litres. Enter saves."}
        </p>
      </div>
    );
  }

  return (
    <WaterTab
      onEditGoal={() => {
        setGoalDraft((goal / 1000).toFixed(1));
        setEditing(true);
      }}
    />
  );
}
