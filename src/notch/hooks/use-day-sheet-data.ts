import { useModel } from "../../app/model";
import { formatFocusMs, formatWaterMl, formatCount } from "../../app/format";

export function useDaySheetData() {
  const { daySheet } = useModel();
  const card = daySheet.card;

  const focusValue = card?.focusMs ?? null;
  const focusAverage = card?.averages.focusMs ?? null;

  const waterValue = card?.waterMl ?? null;
  const waterAverage = card?.averages.waterMl ?? null;

  const tasksDone = card?.tasksDone ?? null;
  const tasksTotal = card?.tasksTotal ?? null;
  const tasksAverage = card?.averages.tasksDone ?? null;
  const tasksFormat = (value: number) => `${Math.round(value)}`;

  const tokens = card?.tokens ?? [];
  const tokensUnavailable = card?.tokensUnavailable ?? [];
  const tokensAverage = card?.averages.tokenTotal ?? null;

  const tracksValue = card?.tracksPlayed ?? null;
  const tracksAverage = card?.averages.tracksPlayed ?? null;

  return {
    focus: {
      value: focusValue,
      average: focusAverage,
      format: formatFocusMs,
      label: "Focus",
    },

    water: {
      value: waterValue,
      average: waterAverage,
      format: formatWaterMl,
      label: "Water",
      suffix: "",
    },

    tasks: {
      value: tasksDone,
      done: tasksDone,
      total: tasksTotal,
      average: tasksAverage,
      format: tasksFormat,
      label: "Tasks",
      suffix: tasksTotal === null ? " done" : ` of ${tasksTotal}`,
    },

    tokens,
    tokensUnavailable,
    tokensAverage,

    tracks: {
      value: tracksValue,
      average: tracksAverage,
      format: formatCount,
    },

    consistency: {
      active: card?.consistencyActive ?? 0,
      total: card?.consistencyTotal ?? 1,
      days: card?.consistencyDays ?? [],
    },

    skeleton: !!card && !card.date,
  };
}
