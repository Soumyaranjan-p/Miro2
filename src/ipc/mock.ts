import type {
  AppSnapshot,
  BluetoothState,
  CleanupResult,
  DaySheetCard,
  DaySheetSettings,
  DaySheetState,
  PowerState,
  SorterApplyResult,
  SorterPlanRow,
  SorterScanResult,
  SorterSettings,
  SorterState,
  SystemState,
  UserRule,
  UsageSettings,
  UsageState,
  WifiState,
} from "./types";

const BASE = Date.now();

const inMinutes = (minutes: number) => new Date(BASE + minutes * 60_000).toISOString();

/** Preview usage so the dock can be designed in a browser tab. */
export function mockUsageState(): UsageState {
  return {
    providers: [
      {
        id: "zcode",
        present: true,
        enabled: true,
        windows: [
          {
            label: "Today",
            used: 61_200_000,
            limit: 89_285_631,
            percent: 68.5,
            resetsAt: inMinutes(51),
          },
          {
            label: "This week",
            used: 6_500_000,
            limit: 89_285_631,
            percent: 7.3,
            resetsAt: inMinutes(2 * 24 * 60),
          },
        ],
      },
      {
        id: "opencode",
        present: true,
        enabled: true,
        windows: [
          {
            label: "Today",
            used: 24_000_000,
            limit: 118_980_653,
            percent: 20.2,
            resetsAt: inMinutes(51),
          },
          {
            label: "This week",
            used: 210_000_000,
            limit: 237_326_773,
            percent: 88.5,
            resetsAt: inMinutes(3 * 24 * 60),
          },
        ],
      },
      {
        id: "claude",
        present: false,
        enabled: true,
        windows: [],
      },
      {
        id: "codex",
        present: false,
        enabled: true,
        windows: [],
      },
    ],
  };
}

export function mockUsageSettings(): UsageSettings {
  return {
    providers: {},
  };
}

const GB = 1_000_000_000;

export function mockSystemState(): SystemState {
  return {
    cpuPercent: 23,
    ramUsedBytes: 9.6 * GB,
    ramTotalBytes: 16 * GB,
    diskUsedBytes: 618 * GB,
    diskTotalBytes: 953 * GB,
  };
}

/** Preview only: nudge the readout like a working machine would. */
export function driftSystemState(current: SystemState): SystemState {
  const wobble = (value: number, spread: number, floor: number, ceil: number) =>
    Math.min(ceil, Math.max(floor, value + (Math.random() - 0.5) * spread));
  return {
    cpuPercent: wobble(current.cpuPercent, 12, 2, 96),
    ramUsedBytes: wobble(current.ramUsedBytes / GB, 0.4, 3, current.ramTotalBytes / GB) * GB,
    ramTotalBytes: current.ramTotalBytes,
    diskUsedBytes: current.diskUsedBytes,
    diskTotalBytes: current.diskTotalBytes,
  };
}

export function mockPowerState(): PowerState {
  return { charging: false, batteryPercent: 76 };
}

/**
 * Preview only: no Wi-Fi thread exists yet, so a browser tab joins a
 * representative network. `?wifi=<name>` renames it for a rehearsal.
 */
export function mockWifiState(): WifiState {
  let ssid = "Miro Home 5G";
  try {
    ssid = new URLSearchParams(window.location.search).get("wifi") || ssid;
  } catch {
    // A non-browser tab (tests) keeps the default name.
  }
  return { connected: true, ssid };
}

export function mockBluetoothState(): BluetoothState {
  return {
    devices: [
      { id: "bt-a", name: "Pixel Buds Pro", batteryPercent: 68, connected: true },
    ],
  };
}

/** `?water=nogoal` rehearses the first-use goal prompt in a browser tab. */
const goalFromQuery = () => {
  try {
    return new URLSearchParams(window.location.search).get("water") === "nogoal";
  } catch {
    return false;
  }
};

/** Preview snapshot. Mirrors `build_snapshot` on the Rust side; the mutable
 *  blocks carry realistic content so every page can be designed live. */
export function createMockSnapshot(): AppSnapshot {
  // The timer counts from timestamps, exactly like the Rust thread: a running
  // session names the wall-clock moment it ends. ?update=… preview links
  // rest the session, so the update prompt can be reviewed without focus
  // blocking it. The service itself is a no-op outside Tauri, so the prompt
  // reads its preview state from the same query key.
  const previewUpdate = (() => {
    try {
      return new URLSearchParams(window.location.search).get("update");
    } catch {
      return null;
    }
  })();
  const running = previewUpdate ? false : true;
  const endAtMs = BASE + 18 * 60_000 + 42_000;

  return {
    version: 1,
    notch: {
      phase: "collapsed",
      page: "music",
      pagesOrder: [
        "music",
        "widgets",
        "usage",
        "focus",
        "water",
        "shelf",
        "todo",
        "settings",
      ],
      pagesHidden: [],
      minimal: false,
      showClockDate: true,
    },
    settings: {
      theme: "dark",
      language: "en",
      startWithWindows: false,
      hideOnFullscreen: true,
      expandDelayMs: 140,
      collapseDelayMs: 320,
      autoHideDelayMs: 800,
      focusSound: true,
    },
    media: {
      sessionId: "mock:lumen-fields",
      title: "Slow Arc",
      artist: "Lumen Fields",
      album: "Soft Static",
      durationMs: 228_000,
      positionMs: 72_400,
      playing: true,
      artworkUrl: null,
    },
    lyrics: {
      trackKey: "lumen-fields:slow-arc",
      status: "ready",
      activeIndex: 3,
      lines: [
        { atMs: 0, text: "Hold the door, the light is low" },
        { atMs: 14_000, text: "Every window learns the cold" },
        { atMs: 28_000, text: "I keep the map folded small" },
        { atMs: 44_000, text: "A slow arc back to the start" },
        { atMs: 58_000, text: "You said the quiet has a shape" },
        { atMs: 74_000, text: "I drew it once and let it go" },
        { atMs: 90_000, text: "Now the street is full of rain" },
        { atMs: 106_000, text: "And the lights come up again" },
      ],
    },
    focus: {
      running,
      kind: "focus",
      round: 2,
      roundsTotal: 4,
      endAtMs: running ? endAtMs : 0,
      pausedMs: running ? 0 : previewUpdate ? 0 : 6 * 60_000,
      totalMs: 25 * 60_000,
      minutes: 25,
      completedToday: 1,
    },
    water: goalFromQuery()
      ? {
          goalMl: null,
          bottleMl: 250,
          todayMl: 0,
          activeFrom: "08:00",
          activeTo: "22:00",
          entries: [],
        }
      : {
          goalMl: 2000,
          bottleMl: 250,
          todayMl: 900,
          activeFrom: "08:00",
          activeTo: "22:00",
          entries: [
            { atMs: BASE - 5 * 3_600_000, ml: 400 },
            { atMs: BASE - 2 * 3_600_000, ml: 300 },
            { atMs: BASE - 40 * 60_000, ml: 200 },
          ],
        },
    shelf: [
      {
        id: "shelf-brief",
        path: "C:\\Users\\you\\Documents\\Q4 brief.pdf",
        name: "Q4 brief.pdf",
        isDir: false,
        sizeBytes: 2_400_000,
        addedAt: BASE - 80 * 60_000,
        exists: true,
        kind: "file",
        note: null,
      },
      {
        id: "shelf-coast",
        path: "C:\\Users\\you\\Pictures\\coastline.jpg",
        name: "coastline.jpg",
        isDir: false,
        sizeBytes: 5_100_000,
        addedAt: BASE - 26 * 60_000,
        exists: true,
        kind: "file",
        note: null,
      },
      {
        id: "shelf-studio",
        path: "C:\\Users\\you\\Studio",
        name: "Studio",
        isDir: true,
        sizeBytes: null,
        addedAt: BASE - 8 * 60_000,
        exists: true,
        kind: "dir",
        note: null,
      },
      {
        id: "shelf-gone",
        path: "C:\\Users\\you\\Downloads\\notes-old.txt",
        name: "notes-old.txt",
        isDir: false,
        sizeBytes: 1_200,
        addedAt: BASE - 50 * 60_000,
        exists: false,
        kind: "file",
        note: null,
      },
    ],
    todo: [
      {
        id: "todo-invoice",
        title: "Send the invoice",
        done: true,
        dueAt: null,
        completedSheetDay: "2026-01-15",
      },
      {
        id: "todo-motion",
        title: "Review the motion pass",
        done: false,
        dueAt: BASE + 3_600_000,
        completedSheetDay: null,
      },
      {
        id: "todo-studio",
        title: "Book the studio",
        done: false,
        dueAt: null,
        completedSheetDay: null,
      },
      {
        id: "todo-monstera",
        title: "Water the monstera",
        done: true,
        dueAt: null,
        completedSheetDay: "2026-01-15",
      },
    ],
    volume: { volume: 42, muted: false },
  };
}

function tokenLine(
  agent: string,
  model: string,
  total: number,
) {
  const input = Math.round(total * 0.4);
  const cached = Math.round(total * 0.4);
  return {
    user: "you",
    agent,
    model,
    input,
    output: total - input - cached,
    cached,
    total,
  };
}

function averageOf(values: Array<number | null>): number | null {
  const known = values.filter((value): value is number => value !== null).slice(0, 7);
  if (known.length < 3) return null;
  return known.reduce((sum, value) => sum + value, 0) / known.length;
}

/**
 * Preview Day Sheet state. `?daysheet=1` in the browser tab shows a
 * seeded sample card (today, so far) with eight days of history behind
 * its averages; without the param there is no card, like a fresh log.
 * `cleared` models a dismissal inside the preview session.
 */
export function mockDaySheetState(
  cleared?: null,
  settingsOverride?: DaySheetSettings,
): DaySheetState {
  const settings: DaySheetSettings = settingsOverride ?? {
    enabled: true,
    cutoffHour: 4,
    showTime: "22:00",
  };
  const params = new URLSearchParams(window.location.search);
  const preview = params.get("daysheet") === "1";
  if (cleared === null || !preview || !settings.enabled) {
    return { settings, card: null };
  }

  const dayStr = (daysAgo: number) => {
    const date = new Date(BASE);
    date.setDate(date.getDate() - daysAgo);
    const y = date.getFullYear();
    const m = String(date.getMonth() + 1).padStart(2, "0");
    const d = String(date.getDate()).padStart(2, "0");
    return `${y}-${m}-${d}`;
  };
  // Most recent first, eight prior days.
  const focusMinutes = [110, 60, 90, 125, 0, 75, 100, 50];
  const focusRounds = [4, 2, 4, 5, 0, 3, 4, 2];
  const waterMl: Array<number | null> = [1400, 2000, 0, 1500, 900, null, 1800, 1200];
  const tasksDone = [3, 2, 3, 4, 0, 1, 3, 2];
  const tokenTotals = [980_000, 640_000, 1_100_000, 1_450_000, 0, 420_000, 860_000, 720_000];
  const tracks = [13, 9, 12, 17, 0, 11, 14, 8];

  const card: DaySheetCard = {
    date: dayStr(0),
    isCurrentDay: true,
    focusMs: 100 * 60_000,
    focusRounds: 4,
    waterMl: 1_400,
    tasksDone: 3,
    tasksTotal: 8,
    tokens: [
      tokenLine("Claude Code", "claude-sonnet-4-5", 820_000),
      tokenLine("Codex", "gpt-5-codex", 420_000),
    ],
    tokenTotal: 1_240_000,
    tokensUnavailable: ["Cursor"],
    tracksPlayed: 12,
    averages: {
      focusMs: averageOf(focusMinutes.map((minutes) => minutes * 60_000)),
      focusRounds: averageOf(focusRounds),
      waterMl: averageOf(waterMl),
      tasksDone: averageOf(tasksDone),
      tokenTotal: averageOf(tokenTotals),
      tracksPlayed: averageOf(tracks),
    },
    consistencyActive: 6,
    consistencyTotal: 7,
    consistencyDays: [true, true, false, true, true, true, true],
  };
  return { settings, card };
}

/* -- Sorter preview (browser only) --
   A fake Downloads folder with ten documents, so the Sorter page and the
   review window can be judged in a browser tab. Apply/undo mutate this
   in-memory plan only; no real path is ever touched outside Tauri. */

const MOCK_ROOT = "C:\\Users\\Demo\\Downloads";

function mockRow(
  oldName: string,
  newName: string,
  folder: string,
  docType: string,
  confidence: number,
  extra: Partial<SorterPlanRow> = {},
): SorterPlanRow {
  const oldPath = `${MOCK_ROOT}\\${oldName}`;
  return {
    id: oldPath,
    oldPath,
    oldName,
    newName,
    folder,
    destFolder: `${MOCK_ROOT}\\${folder}`,
    destPath: `${MOCK_ROOT}\\${folder}\\${newName}`,
    docType,
    confidence,
    needsReview: confidence < 0.6,
    isDuplicate: false,
    duplicateOf: null,
    sizeBytes: 48_000,
    modifiedMs: BASE,
    reason: `${docType} (${Math.round(confidence * 100)}%)`,
    ...extra,
  };
}

function mockPlan(): SorterPlanRow[] {
  return [
    mockRow("aws-invoice.pdf", "Amazon - Invoice - $1234.00 - 2025-01-12.pdf", "Invoices", "Invoice", 0.9),
    mockRow("statement-jan.pdf", "HDFC Bank - Bank Statement - 2025-01-31.pdf", "Bank Statements", "Bank Statement", 0.75),
    mockRow("boarding-pass.pdf", "IndiGo - Travel Ticket - 2025-02-03.pdf", "Travel", "Travel Ticket", 0.9),
    mockRow("Screenshot 2025-01-01.png", "Screenshot - 2025-01-01.png", "Screenshots", "Screenshot", 0.9),
    mockRow("setup.msi", "setup.msi", "Installers", "Installer", 0.95),
    mockRow("receipt-cafe.pdf", "Cafe Mocha - Receipt - $18.50 - 2025-01-20.pdf", "Receipts", "Receipt", 0.75),
    mockRow("jane-resume.pdf", "Resume - 2024-11-02.pdf", "Resumes", "Resume", 0.75),
    mockRow("copy-of-receipt.pdf", "copy-of-receipt.pdf", "Duplicates", "Receipt", 0.75, {
      isDuplicate: true,
      duplicateOf: `${MOCK_ROOT}\\receipt-cafe.pdf`,
      reason: "Exact duplicate of an earlier file",
    }),
    mockRow("IMG_4021.jpg", "IMG_4021.jpg", "Other", "Other", 0.3, {
      needsReview: true,
      reason: "Low confidence: kept the original name for your review",
    }),
    mockRow("scan0001.pdf", "scan0001.pdf", "Other", "Other", 0.4, {
      needsReview: true,
      reason: "Low confidence: kept the original name for your review",
    }),
  ];
}

let mockSorterRows: SorterPlanRow[] | null = null;
let mockSorterBatch: string | null = null;
let mockSorterFolder: string | null = null;
let mockNeedsReview: SorterPlanRow[] = [];

export function mockSorterScan(folder: string): SorterScanResult {
  mockSorterFolder = folder;
  mockSorterRows = mockPlan();
  mockNeedsReview = mockSorterRows.filter((r) => r.needsReview);
  return {
    folder,
    rows: mockSorterRows,
    skipped: 3,
    needsReview: mockNeedsReview.length,
  };
}

export function mockSorterApply(rows: SorterPlanRow[]): SorterApplyResult {
  mockSorterBatch = `b${Date.now()}`;
  const movedPaths = new Set(rows.map((r) => r.oldPath));
  mockSorterRows = (mockSorterRows ?? mockPlan()).filter((r) => !movedPaths.has(r.oldPath));
  mockNeedsReview = mockNeedsReview.filter((r) => !movedPaths.has(r.oldPath));
  return { batchId: mockSorterBatch, moved: rows, errors: [] };
}

export function mockSorterUndo(): string[] {
  // Preview only: restoring the full plan reads as a complete undo.
  mockSorterRows = mockPlan();
  mockNeedsReview = mockSorterRows.filter((r) => r.needsReview);
  mockSorterBatch = null;
  return [];
}

export function mockSorterState(): SorterState {
  return {
    folder: mockSorterFolder ?? MOCK_ROOT,
    autoSort: false,
    watchedFolders: mockSorterFolder ? [mockSorterFolder] : [],
    lastBatchId: mockSorterBatch,
    lastBatchCount: mockSorterBatch ? 3 : 0,
    totalMoved: mockSorterBatch ? 3 : 0,
    needsReview: mockNeedsReview,
  };
}

export function mockSorterSettings(): SorterSettings {
  return {
    folder: mockSorterFolder ?? MOCK_ROOT,
    companies: [],
    autoSort: false,
    watchedFolders: [],
  };
}

/** Browser-preview watcher state: toggling Auto-sort in Settings sticks
 *  for the tab, and `?transient=sorted` plays one sample card. */
export const mockSorterAuto: { enabled: boolean; folders: string[] } = {
  enabled: false,
  folders: [],
};

export const mockSorterAutoEvent = {
  oldPath: `${MOCK_ROOT}\\aws-invoice.pdf`,
  newPath: `${MOCK_ROOT}\\Invoices\\Amazon - Invoice - $1234.00 - 2025-01-12.pdf`,
  newName: "Amazon - Invoice - $1234.00 - 2025-01-12.pdf",
  folder: "Invoices",
  batchId: "b-preview",
};

/* -- Phase 3 preview: Clean Up groups and user rules -- */

export function mockCleanupScan(folder: string): CleanupResult {
  const base = mockPlan();
  const toRow = (r: SorterPlanRow, reason: string): SorterPlanRow => ({
    ...r,
    folder: "Review for deletion",
    destFolder: `${folder}\\Review for deletion`,
    destPath: `${folder}\\Review for deletion\\${r.oldName}`,
    newName: r.oldName,
    kind: "cleanup",
    reason,
    modifiedMs: BASE - 200 * 86_400_000,
  });
  const old = toRow(base[4], "Installer, untouched for 200 days");
  const shot = toRow(base[3], "Screenshot from 200 days ago");
  const untouched = toRow(base[1], "Not touched in 200 days");
  const large = { ...toRow(base[0], "51200000 bytes"), modifiedMs: BASE - 86_400_000, sizeBytes: 51_200_000 };
  return {
    folder,
    groups: [
      { id: "installers", label: "Installers you may have already run", rows: [old] },
      { id: "screenshots", label: "Screenshots older than 30 days", rows: [shot] },
      { id: "untouched", label: "Not touched in 6 months", rows: [untouched] },
      { id: "largest", label: "Largest files", rows: [large] },
    ],
  };
}

let mockRules: UserRule[] = [
  {
    id: "r-mock-1",
    name: "Cafe receipts",
    keyword: "cafe",
    docType: "",
    folder: "Food Receipts",
    subfolder: "month",
  },
];

export function mockRulesGet(): UserRule[] {
  return mockRules.map((r) => ({ ...r }));
}

export function mockRulesSet(rules: UserRule[]): void {
  for (const rule of rules) {
    const label = rule.name.trim() || "Unnamed rule";
    if (!rule.keyword.trim() && !rule.docType.trim()) {
      throw new Error(
        `${label} needs something to match: give it a word to look for, or a document type.`,
      );
    }
    if (!rule.folder.trim() || /[<>:"/\\|?*]/.test(rule.folder)) {
      throw new Error(
        `${label} has an unusable folder name "${rule.folder}". Folder names cannot contain < > : " / \\ | ? * or end with a dot or space.`,
      );
    }
  }
  mockRules = rules.map((r) => ({ ...r }));
}
