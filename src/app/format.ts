const clockFormatter = new Intl.DateTimeFormat(undefined, {
  hour: "2-digit",
  minute: "2-digit",
  hour12: false,
});

export function formatClock(date: Date): string {
  return clockFormatter.format(date);
}

export function formatDuration(ms: number): string {
  const total = Math.max(0, Math.round(ms / 1000));
  const hours = Math.floor(total / 3600);
  const minutes = Math.floor((total % 3600) / 60);
  const seconds = total % 60;

  if (hours > 0) {
    return `${hours}:${minutes.toString().padStart(2, "0")}:${seconds
      .toString()
      .padStart(2, "0")}`;
  }
  return `${minutes}:${seconds.toString().padStart(2, "0")}`;
}

export function formatBytes(bytes: number | null): string {
  if (bytes === null) return "Folder";
  if (bytes < 1024) return `${bytes} B`;
  const units = ["KB", "MB", "GB", "TB"];
  let value = bytes / 1024;
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit += 1;
  }
  return `${value < 10 ? value.toFixed(1) : Math.round(value)} ${units[unit]}`;
}

export function formatLiters(ml: number): string {
  return (ml / 1000).toFixed(1);
}

/** Focus totals read as `1h 05m`, never a colon clock. */
export function formatFocusMs(ms: number): string {
  const totalMinutes = Math.max(0, Math.round(ms / 60_000));
  const hours = Math.floor(totalMinutes / 60);
  const minutes = totalMinutes % 60;
  if (hours > 0) {
    return `${hours}h ${minutes.toString().padStart(2, "0")}m`;
  }
  return `${minutes}m`;
}

export function formatWaterMl(ml: number): string {
  if (ml >= 1000) {
    return `${(ml / 1000).toFixed(1).replace(/\.0$/, "")} L`;
  }
  return `${Math.round(ml)} ml`;
}

/** Token counts: raw below a thousand, then the K/M quota shape. */
export function formatTokenCount(value: number): string {
  if (value < 1000) return `${Math.round(value)}`;
  return formatTokens(value);
}

/** Averages of counts: one decimal when it carries information. */
export function formatCount(value: number): string {
  const rounded = Math.round(value * 10) / 10;
  return Number.isInteger(rounded) ? `${rounded}` : rounded.toFixed(1);
}

/** Quota sizes read as K/M; below a million nobody wants decimals. */
export function formatTokens(value: number): string {
  if (value >= 1_000_000) {
    const millions = value / 1_000_000;
    const digits = millions >= 100 ? 0 : 1;
    const text = millions.toFixed(digits).replace(/\.0$/, "");
    return `${text}M`;
  }
  return `${Math.max(1, Math.round(value / 1000))}K`;
}

export function formatDue(at: number | null): string {
  if (at === null) return "";
  return new Intl.DateTimeFormat(undefined, {
    hour: "2-digit",
    minute: "2-digit",
    hour12: false,
  }).format(new Date(at));
}
