import { useEffect, useState } from "react";
import { open as openDialog } from "@tauri-apps/plugin-dialog";

import {
  isTauri,
  sorterOpenReview,
  sorterScan,
  sorterSettingsGet,
  sorterSettingsSet,
  sorterState,
  sorterUndo,
} from "../../ipc/client";
import type { SorterScanResult, SorterState } from "../../ipc/types";
import { SorterIcon, UndoIcon } from "../../ui/icons";

/**
 * Sorter (Phase 1): pick a folder, scan it (preview only, nothing moves),
 * then open the review window to check each proposed rename before Sort.
 *
 * The page leads with the folder, like Water leads with the day's count:
 * a three-fact strip (auto-sort, last sort, needs review) replaces the old
 * title row and dead space above the actions. Keeping the facts visible
 * matters most when review is waiting, so review never swaps auto-sort out.
 * The notch stays a glance surface; the decision lives in the review window
 * with room to read old name, new name and folder side by side.
 */

type Status =
  | { kind: "idle" }
  | { kind: "scanning" }
  | { kind: "ready" }
  | { kind: "done"; text: string }
  | { kind: "error"; text: string; detail?: string };

function baseName(path: string): string {
  const clean = path.replace(/[/\\]+$/, "");
  const parts = clean.split(/[/\\]/);
  return parts[parts.length - 1] || clean;
}

function fileCount(count: number): string {
  return `${count} file${count === 1 ? "" : "s"}`;
}

export function SorterPage() {
  const [folder, setFolder] = useState<string | null>(null);
  const [state, setState] = useState<SorterState | null>(null);
  const [scan, setScan] = useState<SorterScanResult | null>(null);
  const [status, setStatus] = useState<Status>({ kind: "idle" });

  const refresh = async () => {
    try {
      const loaded = await sorterState();
      setState(loaded);
      if (loaded.folder) setFolder(loaded.folder);
    } catch {
      // The page still renders its empty state; Scan reports real errors.
    }
  };

  useEffect(() => {
    void refresh();
  }, []);

  const chooseFolder = async () => {
    if (!isTauri) {
      const fake = "C:\\Users\\Demo\\Downloads";
      setFolder(fake);
      setScan(null);
      setStatus({ kind: "idle" });
      return;
    }
    try {
      const picked = await openDialog({
        directory: true,
        multiple: false,
        title: "Choose a folder to sort",
      });
      if (typeof picked === "string" && picked) {
        setFolder(picked);
        setScan(null);
        setStatus({ kind: "idle" });
        const settings = await sorterSettingsGet().catch(() => null);
        if (settings) {
          await sorterSettingsSet({ ...settings, folder: picked }).catch(() => undefined);
        }
      }
    } catch (error) {
      setStatus({
        kind: "error",
        text: "Couldn't open the folder picker. Try again.",
        detail: String(error),
      });
    }
  };

  const runScan = async () => {
    if (!folder || status.kind === "scanning") return;
    setStatus({ kind: "scanning" });
    try {
      const result = await sorterScan(folder);
      setScan(result);
      setStatus({ kind: "ready" });
      void refresh();
    } catch (error) {
      setScan(null);
      setStatus({
        kind: "error",
        text: "Couldn't scan this folder. Try again.",
        detail: String(error),
      });
    }
  };

  const undoLast = async () => {
    setStatus({ kind: "scanning" });
    try {
      const errors = await sorterUndo({});
      await refresh();
      setScan(null);
      if (errors.length > 0) {
        setStatus({
          kind: "error",
          text: "Couldn't restore every file.",
          detail: errors.join("\n"),
        });
      } else {
        setStatus({ kind: "done", text: "Undone. Files are back where they were." });
      }
    } catch (error) {
      setStatus({
        kind: "error",
        text: "Couldn't undo the last sort.",
        detail: String(error),
      });
    }
  };

  const busy = status.kind === "scanning";
  const readyCount = scan ? scan.rows.length : 0;
  const reviewCount = scan ? scan.needsReview : (state?.needsReview.length ?? 0);
  const canUndo = Boolean(state?.lastBatchId);
  const lastSortCount = canUndo ? (state?.lastBatchCount ?? 0) : 0;

  const statusText = (): string => {
    switch (status.kind) {
      case "scanning":
        return "Looking through the folder…";
      case "ready":
        if (scan && scan.rows.length === 0) {
          return state && state.totalMoved > 0
            ? "Nothing new to sort in this folder."
            : "Nothing to sort in this folder.";
        }
        return `${fileCount(readyCount)} found. Nothing moves until you sort.`;
      case "done":
      case "error":
        return status.text;
      default:
        if (!folder) return "Pick a folder to scan. Nothing moves until you sort.";
        if (reviewCount > 0) {
          return `${fileCount(reviewCount)} ${reviewCount === 1 ? "needs" : "need"} your review.`;
        }
        if (canUndo) return "Scan to check for new files.";
        return "Scan previews every rename. Nothing moves yet.";
    }
  };

  const statusTitle =
    status.kind === "error" ? (status.detail ?? status.text) : statusText();

  const facts = folder ? (
    <>
      <span className="t-label sorter-fact-label">Auto-sort</span>
      <span
        className={`t-body sorter-fact-value${state?.autoSort ? "" : " sorter-fact-off"}`}
        data-on={state?.autoSort ? "true" : undefined}
      >
        <i aria-hidden="true" />
        {state ? (state.autoSort ? "On" : "Off") : "—"}
      </span>
    </>
  ) : null;

  return (
    <div
      className="page sorter-page"
      data-empty={!folder || undefined}
      aria-busy={busy || undefined}
    >
      {!folder ? (
        <>
          <div className="sorter-empty">
            <SorterIcon size={20} className="sorter-empty-icon" aria-hidden="true" />
            <p className="t-title sorter-empty-title">Nothing sorted yet</p>
            <p className="t-label sorter-empty-hint">
              Pick a folder to scan. Nothing moves until you sort.
            </p>
          </div>
          {status.kind === "error" && (
            <p
              className="t-body sorter-status sorter-status-error"
              role="alert"
              title={statusTitle}
            >
              {status.text}
            </p>
          )}
          <div className="sorter-actions sorter-actions-empty">
            <button
              type="button"
              className="t-label sorter-btn sorter-btn-primary"
              onClick={() => void chooseFolder()}
            >
              Choose folder
            </button>
          </div>
        </>
      ) : (
        <>
          <div className="sorter-head">
            <p className="t-display sorter-folder" title={folder}>
              {baseName(folder) || folder}
            </p>
            <button
              type="button"
              className="t-label sorter-btn sorter-btn-quiet sorter-change"
              onClick={() => void chooseFolder()}
              aria-label={`Change folder, currently ${folder}`}
            >
              Change
            </button>
          </div>

          <div className="sorter-facts">
            <div className="sorter-fact">{facts}</div>
            <div className="sorter-fact">
              <span className="t-label sorter-fact-label">Last sort</span>
              <span
                className={`t-body sorter-fact-value${canUndo ? "" : " sorter-fact-off"}`}
              >
                <span className="tnum">
                  {canUndo ? fileCount(lastSortCount) : "None yet"}
                </span>
              </span>
            </div>
            <div className="sorter-fact">
              <span className="t-label sorter-fact-label">Needs review</span>
              {reviewCount > 0 ? (
                <button
                  type="button"
                  className="t-body sorter-fact-value sorter-fact-review"
                  disabled={busy}
                  onClick={() => void sorterOpenReview()}
                  aria-label={`${reviewCount} ${reviewCount === 1 ? "file needs" : "files need"} review. Open the review window`}
                  title="Open the review window"
                >
                  <span className="tnum">{fileCount(reviewCount)}</span>
                </button>
              ) : (
                <span className="t-body sorter-fact-value sorter-fact-off">
                  <span className="tnum">0</span>
                </span>
              )}
            </div>
          </div>

          <p
            className={`t-body sorter-status${status.kind === "error" ? " sorter-status-error" : ""}`}
            role={status.kind === "error" ? "alert" : "status"}
            title={statusTitle}
          >
            {statusText()}
          </p>

          <div className="sorter-actions">
            {busy ? (
              <button
                type="button"
                className="t-label sorter-btn sorter-btn-primary"
                disabled
              >
                Scanning…
              </button>
            ) : scan && scan.rows.length > 0 ? (
              <>
                <button
                  type="button"
                  className="t-label sorter-btn sorter-btn-primary"
                  onClick={() => void sorterOpenReview()}
                  aria-label={`Review ${readyCount} planned ${readyCount === 1 ? "rename" : "renames"} in the review window`}
                >
                  Review {readyCount} file{readyCount === 1 ? "" : "s"}
                </button>
                <button
                  type="button"
                  className="t-label sorter-btn sorter-btn-quiet"
                  onClick={() => void runScan()}
                >
                  Rescan
                </button>
              </>
            ) : (
              <button
                type="button"
                className="t-label sorter-btn sorter-btn-primary"
                onClick={() => void runScan()}
              >
                {scan ? "Scan again" : "Scan"}
              </button>
            )}
            <button
              type="button"
              className="t-label sorter-btn sorter-btn-quiet"
              disabled={busy}
              onClick={() => void sorterOpenReview("cleanup")}
              aria-label="Open Clean Up in the review window"
            >
              Clean up
            </button>
            <button
              type="button"
              className="t-label sorter-btn sorter-btn-quiet"
              disabled={!canUndo || busy}
              onClick={() => void undoLast()}
              aria-label={
                canUndo
                  ? `Undo the last sort, ${fileCount(lastSortCount)}`
                  : "Undo the last sort"
              }
            >
              <UndoIcon size={12} aria-hidden="true" />
              <span>Undo last</span>
            </button>
          </div>
        </>
      )}
    </div>
  );
}
