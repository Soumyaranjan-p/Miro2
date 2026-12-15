import { useCallback, useEffect, useRef, useState } from "react";

import { useModel } from "../app/model";
import { isTauri, notchExpand, notchTyping } from "../ipc/client";
import {
  dismissPendingUpdate,
  downloadAndInstallUpdate,
  getUpdaterState,
  subscribeUpdater,
  type UpdaterState,
} from "../services/updater";
import { UpdateDownloadIcon, UpdateRetryIcon } from "../ui/icons";

/* Update prompt in the island's transient card language: one raised plate,
   icon well on the left, copy in the middle, actions on the right. It does
   not auto-install. An active focus session blocks the install button and
   keeps the prompt open until the session ends.
   
   Motion rules the flow needs:
   - available, downloading, installing and error move the notch to expanded.
   - installing holds the expanded phase, so a stray click cannot collapse it.
   - later (dismiss) releases the hold and lets hover take it back.
   - error stays until the user dismisses it or tries again.
   - installed shows briefly. On Windows the installer usually restarts the
     app, so this state is only a fallback. */

const INSTALLED_SHOW_MS = 2_400;

function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${Math.round(bytes / 1024)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

/* States a user must see: the notch goes expanded and stays until the user
   acts or the flow ends. Focus is the one exception: while a session runs,
   the prompt waits in the background instead of stealing the island. */
function shouldShowIsland(status: UpdaterState["status"], focusActive: boolean): boolean {
  if (focusActive) return false;
  return (
    status === "available" ||
    status === "downloading" ||
    status === "installing" ||
    status === "error" ||
    status === "installed"
  );
}

export function UpdatePrompt() {
  const { snapshot, phase, isPreview, setPreviewPhase } = useModel();
  const [updater, setUpdater] = useState<UpdaterState>(() => getUpdaterState());
  const [dismissedVersion, setDismissedVersion] = useState<string | null>(null);
  const [installedTick, setInstalledTick] = useState(0);
  const expandedForRef = useRef<string | null>(null);
  const heldRef = useRef(false);

  useEffect(() => subscribeUpdater(setUpdater), []);

  const focusActive = snapshot.focus.running || snapshot.focus.pausedMs > 0;
  const status = updater.status;
  const version = updater.pendingVersion;
  const showError =
    status === "error" && (Boolean(version) || updater.errorIsSignature);

  const visible =
    !focusActive &&
    dismissedVersion !== version &&
    (status === "available" ||
      status === "downloading" ||
      status === "installing" ||
      status === "installed" ||
      showError);

  const holdIsland = isTauri && shouldShowIsland(status, focusActive);

  /* When a state the user must see arrives, open the island once for that
     state and version. The ref stops repeat clicks fighting the user. */
  useEffect(() => {
    if (!visible) return;
    const key = `${status}:${version ?? ""}`;
    if (expandedForRef.current === key) return;
    expandedForRef.current = key;
    if (isPreview) {
      if (phase !== "expanded") setPreviewPhase("expanded");
      return;
    }
    void notchExpand();
  }, [visible, status, version, isPreview, phase, setPreviewPhase]);

  /* Hold the expanded phase while download, install, error or done is on
     screen. notchTyping(true) is the existing hold: it keeps the island
     expanded against the mouse leaving, and gives the window focus so the
     buttons can take a click. We only turn the hold off when the prompt
     leaves, not while a preview (browser) is in use. */
  useEffect(() => {
    if (!isTauri) return;
    if (holdIsland && !heldRef.current) {
      heldRef.current = true;
      void notchTyping(true);
    }
    if (!holdIsland && heldRef.current) {
      heldRef.current = false;
      expandedForRef.current = null;
      void notchTyping(false);
    }
  }, [holdIsland]);

  /* Release on unmount too, so a closed view never leaves the island held. */
  useEffect(
    () => () => {
      if (heldRef.current && isTauri) void notchTyping(false);
    },
    [],
  );

  /* Installed fallback: show "Update complete", then clear. The hold effect
     above releases the island when status leaves shouldShowIsland. */
  useEffect(() => {
    if (status !== "installed") return;
    setInstalledTick((tick) => tick + 1);
    const timer = window.setTimeout(() => {
      void dismissPendingUpdate();
    }, INSTALLED_SHOW_MS);
    return () => window.clearTimeout(timer);
  }, [status]);

  const install = useCallback(() => {
    if (focusActive) return;
    if (isPreview) setPreviewPhase("expanded");
    else void notchExpand();
    void downloadAndInstallUpdate();
  }, [focusActive, isPreview, setPreviewPhase]);

  const later = useCallback(() => {
    /* Smooth return: clear the pending update first, then the hold effect
       releases the island. Hover and the normal collapse then take over,
       so the previous appropriate state comes back on its own. */
    setDismissedVersion(version);
    expandedForRef.current = null;
    void dismissPendingUpdate();
  }, [version]);

  const retry = useCallback(() => {
    if (focusActive) return;
    setDismissedVersion(null);
    expandedForRef.current = null;
    if (isPreview) setPreviewPhase("expanded");
    else void notchExpand();
    void downloadAndInstallUpdate();
  }, [focusActive, isPreview, setPreviewPhase]);

  if (!visible) return null;

  const busy = status === "downloading" || status === "installing";
  const installed = status === "installed";
  const percent =
    updater.contentLength && updater.contentLength > 0
      ? Math.min(100, Math.round((updater.downloadedBytes / updater.contentLength) * 100))
      : null;

  const title = installed
    ? "Update complete"
    : status === "installing"
      ? "Installing update"
      : status === "downloading"
        ? "Downloading update"
        : showError
          ? "Update did not install"
          : `Update ${version ?? ""} is ready`;

  const sub = installed
    ? "Miro will restart to finish."
    : status === "installing"
      ? "Keep this open. Miro will restart when the installer finishes."
      : status === "downloading"
        ? percent != null
          ? `${percent}% · ${formatBytes(updater.downloadedBytes)} of ${formatBytes(updater.contentLength ?? 0)}`
          : `Downloaded ${formatBytes(updater.downloadedBytes)}`
        : showError
          ? updater.errorIsSignature
            ? "The download signature did not match. Miro did not install it."
            : "The download stopped. Check your connection and try again."
          : "Install now, or wait until later.";

  return (
    <div className="update-prompt" data-phase={phase} role="status" aria-live="polite">
      <div className="update-prompt-card" data-status={status}>
        <span className="update-prompt-well" aria-hidden="true">
          {showError ? <UpdateRetryIcon /> : <UpdateDownloadIcon />}
        </span>

        <span className="update-prompt-copy">
          <span className="update-prompt-head">
            <span className="update-prompt-title t-body">{title}</span>
            <span className="update-prompt-sub t-label">{sub}</span>
          </span>

          {busy && (
            <span
              className="update-prompt-track"
              role="progressbar"
              aria-label="Update download progress"
              aria-valuemin={0}
              aria-valuemax={100}
              aria-valuenow={percent ?? undefined}
            >
              <span
                className="update-prompt-fill"
                data-indeterminate={percent == null}
                style={{ transform: `scaleX(${percent == null ? 0 : percent / 100})` }}
              />
            </span>
          )}
        </span>

        <span className="update-prompt-actions">
          {installed ? (
            <span className="update-prompt-done t-label" aria-key={installedTick}>
              Done
            </span>
          ) : showError ? (
            <>
              <button
                type="button"
                className="update-prompt-primary"
                onClick={retry}
                disabled={focusActive}
              >
                Try again
              </button>
              <button type="button" className="update-prompt-quiet" onClick={later}>
                Later
              </button>
            </>
          ) : (
            <>
              <button
                type="button"
                className="update-prompt-primary"
                onClick={install}
                disabled={busy || focusActive}
                aria-label={focusActive ? "Install update unavailable during focus" : "Install update now"}
              >
                {status === "downloading"
                  ? "Downloading…"
                  : status === "installing"
                    ? "Installing…"
                    : "Update now"}
              </button>
              <button
                type="button"
                className="update-prompt-quiet"
                onClick={later}
                disabled={busy}
              >
                Later
              </button>
            </>
          )}
        </span>
      </div>
    </div>
  );
}
