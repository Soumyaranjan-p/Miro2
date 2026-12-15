import {
  check,
  type DownloadEvent,
  type Update,
} from "@tauri-apps/plugin-updater";

import { isTauri } from "../ipc/client";

/* The one owner of the Tauri updater plugin.
   Auto checks run 10 s after start, then every 6 h. A check only records
   that an update exists. Nothing downloads or installs on its own:
   install waits for an explicit call, which is where user consent lives. */

export type UpdaterStatus =
  | "idle"
  | "checking"
  | "available"
  | "downloading"
  | "installing"
  | "error"
  // The install finished, but the app did not restart on its own. The
  // prompt shows this briefly, then the island returns.
  | "installed";

export interface UpdaterState {
  status: UpdaterStatus;
  /** Version running now, set when the server announces a newer one. */
  currentVersion: string | null;
  /** Newer version waiting for consent, if any. */
  pendingVersion: string | null;
  downloadedBytes: number;
  contentLength: number | null;
  error: string | null;
  /** True when the last failure was a signature check, so the prompt can
      say the download was not trusted instead of a network problem. */
  errorIsSignature: boolean;
}

const INITIAL_CHECK_DELAY_MS = 10_000;
const CHECK_INTERVAL_MS = 6 * 60 * 60 * 1000;
const CHECK_TIMEOUT_MS = 30_000;

/* Preview only: `?update=available|downloading|installing|error|installed`
   opens the browser preview on one update state, so each prompt can be
   reviewed without a real release and a Tauri window. Tauri loads the app
   without a query string, so this never runs there. */
function previewState(): UpdaterState | null {
  if (isTauri) return null;
  let kind: string | null = null;
  try {
    kind = new URLSearchParams(window.location.search).get("update");
  } catch {
    return null;
  }
  const base: UpdaterState = {
    status: "idle",
    currentVersion: "0.1.0",
    pendingVersion: "0.2.0",
    downloadedBytes: 0,
    contentLength: 42 * 1024 * 1024,
    error: null,
    errorIsSignature: false,
  };
  if (kind === "available") return { ...base, status: "available" };
  if (kind === "downloading")
    return { ...base, status: "downloading", downloadedBytes: 26_000_000 };
  if (kind === "installing")
    return { ...base, status: "installing", downloadedBytes: 42 * 1024 * 1024 };
  if (kind === "error")
    return { ...base, status: "error", error: "Network request failed", downloadedBytes: 12_000_000 };
  if (kind === "installed")
    return { ...base, status: "installed", downloadedBytes: 42 * 1024 * 1024 };
  return null;
}

let state: UpdaterState = previewState() ?? {
  status: "idle",
  currentVersion: null,
  pendingVersion: null,
  downloadedBytes: 0,
  contentLength: null,
  error: null,
  errorIsSignature: false,
};

const listeners = new Set<(state: UpdaterState) => void>();

/* The announced update, held until it is installed or dismissed. */
let pending: Update | null = null;
let checkInFlight: Promise<void> | null = null;
let installInFlight: Promise<void> | null = null;
let initialTimer: ReturnType<typeof setTimeout> | null = null;
let intervalTimer: ReturnType<typeof setInterval> | null = null;
/* Bumped on stop, so a check that lands after unmount drops its result
   (and closes its update resource) instead of writing state. */
let generation = 0;

function setState(patch: Partial<UpdaterState>): void {
  state = { ...state, ...patch };
  for (const listener of listeners) listener(state);
}

export function getUpdaterState(): UpdaterState {
  return state;
}

export function subscribeUpdater(
  listener: (state: UpdaterState) => void,
): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

function isSignatureError(error: unknown): boolean {
  return /sign|verif|signature|unauthorized/i.test(errorMessage(error));
}

/**
 * Ask the update server once. Concurrent calls share the one running
 * check, and a call made while an update waits for consent is a no-op.
 * A missing release, a bad endpoint or no network lands in `error`
 * state and logs a warning. It never throws into the app.
 */
export function checkForUpdate(): Promise<void> {
  if (!isTauri || pending) return Promise.resolve();
  if (state.status === "downloading" || state.status === "installing") {
    return Promise.resolve();
  }
  if (checkInFlight) return checkInFlight;

  const gen = generation;
  setState({ status: "checking", error: null });
  checkInFlight = (async () => {
    try {
      const update = await check({ timeout: CHECK_TIMEOUT_MS });
      if (gen !== generation) {
        await update?.close().catch(() => {});
        return;
      }
      if (update) {
        pending = update;
        setState({
          status: "available",
          currentVersion: update.currentVersion,
          pendingVersion: update.version,
          downloadedBytes: 0,
          contentLength: null,
        });
      } else {
        setState({
          status: "idle",
          currentVersion: null,
          pendingVersion: null,
        });
      }
    } catch (error) {
      if (gen !== generation) return;
      console.warn("[updater] update check failed", error);
      setState({
        status: "error",
        error: errorMessage(error),
        errorIsSignature: isSignatureError(error),
      });
    } finally {
      checkInFlight = null;
    }
  })();
  return checkInFlight;
}

/**
 * Download the pending update and install it. Call this only after the
 * user says yes. On Windows the installer takes over and exits the app.
 * A failed download drops the update resource, so the next check
 * fetches it fresh.
 */
export function downloadAndInstallUpdate(
  onProgress?: (event: DownloadEvent) => void,
): Promise<void> {
  if (!isTauri || !pending || installInFlight) return Promise.resolve();

  const update = pending;
  setState({
    status: "downloading",
    downloadedBytes: 0,
    contentLength: null,
    error: null,
    errorIsSignature: false,
  });
  installInFlight = (async () => {
    try {
      await update.downloadAndInstall((event) => {
        if (event.event === "Started") {
          setState({
            status: "downloading",
            contentLength: event.data.contentLength ?? null,
          });
        } else if (event.event === "Progress") {
          setState({
            status: "downloading",
            downloadedBytes: state.downloadedBytes + event.data.chunkLength,
          });
        } else {
          setState({ status: "installing" });
        }
        onProgress?.(event);
      });
      /* Reaching here means Windows did not restart the app for us.
         Show a completed state before the prompt clears itself. */
      pending = null;
      setState({
        status: "installed",
        pendingVersion: update.version,
        currentVersion: update.currentVersion,
        downloadedBytes: state.contentLength ?? state.downloadedBytes,
        contentLength: state.contentLength,
      });
    } catch (error) {
      console.warn("[updater] update install failed", error);
      /* Keep the pending update so Retry can download it again. The plugin
         drops a download that fails its signature check on its own. */
      setState({
        status: "error",
        error: errorMessage(error),
        errorIsSignature: isSignatureError(error),
      });
    } finally {
      installInFlight = null;
      if (!pending) await update.close().catch(() => {});
    }
  })();
  return installInFlight;
}

/** Drop the pending update without installing it, and free its resource. */
export async function dismissPendingUpdate(): Promise<void> {
  const update = pending;
  pending = null;
  setState({
    status: "idle",
    pendingVersion: null,
    downloadedBytes: 0,
    contentLength: null,
    error: null,
    errorIsSignature: false,
  });
  await update?.close().catch(() => {});
}

/** Start the 10 s first check and the 6 h repeat. Safe to call twice. */
export function startAutoUpdater(): void {
  if (!isTauri || initialTimer !== null || intervalTimer !== null) return;
  initialTimer = setTimeout(() => {
    initialTimer = null;
    void checkForUpdate();
  }, INITIAL_CHECK_DELAY_MS);
  intervalTimer = setInterval(() => {
    void checkForUpdate();
  }, CHECK_INTERVAL_MS);
}

/** Stop both timers. A check still running drops its result. */
export function stopAutoUpdater(): void {
  generation += 1;
  if (initialTimer !== null) {
    clearTimeout(initialTimer);
    initialTimer = null;
  }
  if (intervalTimer !== null) {
    clearInterval(intervalTimer);
    intervalTimer = null;
  }
}
