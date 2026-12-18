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
 * The page fits the 126px island strip: title, folder, status, actions.
 * Reason: the notch is a glance surface; the decision belongs in a window
 * with room to read old name, new name and folder side by side.
 */

type Status =
  | { kind: "idle" }
  | { kind: "scanning" }
  | { kind: "ready" }
  | { kind: "done"; text: string }
  | { kind: "error"; text: string };

function baseName(path: string): string {
  const clean = path.replace(/[/\\]+$/, "");
  const parts = clean.split(/[/\\]/);
  return parts[parts.length - 1] || clean;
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
      setStatus({ kind: "error", text: `Could not open the picker: ${String(error)}` });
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
      setStatus({ kind: "error", text: String(error) });
    }
  };

  const undoLast = async () => {
    setStatus({ kind: "scanning" });
    try {
      const errors = await sorterUndo({});
      await refresh();
      setScan(null);
      setStatus(
        errors.length > 0
          ? { kind: "error", text: errors[0] }
          : { kind: "done", text: "Undone. Files are back where they were." },
      );
    } catch (error) {
      setStatus({ kind: "error", text: String(error) });
    }
  };

  const busy = status.kind === "scanning";
  const readyCount = scan ? scan.rows.length : 0;
  const reviewCount = scan ? scan.needsReview : (state?.needsReview.length ?? 0);
  const canUndo = Boolean(state?.lastBatchId);

  const statusText = (): string => {
    switch (status.kind) {
      case "scanning":
        return "Looking through the folder…";
      case "ready":
        return scan && scan.rows.length === 0
          ? "Nothing to sort in this folder."
          : `${readyCount} file${readyCount === 1 ? "" : "s"} ready to review${
              reviewCount > 0 ? `, ${reviewCount} need${reviewCount === 1 ? "s" : ""} review` : ""
            }.`;
      case "done":
      case "error":
        return status.text;
      default:
        if (!folder) return "Choose a folder to sort its files by content.";
        if (canUndo && state)
          return `Last sort moved ${state.lastBatchCount} file${state.lastBatchCount === 1 ? "" : "s"}.`;
        return "Scan previews every rename. Nothing moves until you Sort.";
    }
  };

  return (
    <div className="page sorter-page">
      <div className="sorter-head">
        <span className="sorter-head-icon" aria-hidden="true">
          <SorterIcon size={13} />
        </span>
        <p className="t-title sorter-title">Sorter</p>
        {reviewCount > 0 ? (
          <button
            type="button"
            className="sorter-review-badge"
            onClick={() => void sorterOpenReview()}
            aria-label={`${reviewCount} files need review. Open the review window`}
          >
            {reviewCount} to review
          </button>
        ) : (
          state &&
          state.totalMoved > 0 && (
            <span className="t-label sorter-head-meta tnum">
              {state.totalMoved} sorted
            </span>
          )
        )}
      </div>

      <div className="sorter-folder-row">
        <span className="sorter-folder-name" title={folder ?? undefined}>
          {folder ? baseName(folder) : "No folder chosen"}
        </span>
        <button
          type="button"
          className="sorter-btn sorter-btn-quiet"
          onClick={() => void chooseFolder()}
          aria-label={folder ? `Change folder, currently ${folder}` : "Choose a folder to sort"}
        >
          Choose
        </button>
      </div>

      <p
        className={`t-label sorter-status${status.kind === "error" ? " sorter-status-error" : ""}`}
        role={status.kind === "error" ? "alert" : "status"}
      >
        {statusText()}
      </p>

      <div className="sorter-actions">
        <button
          type="button"
          className="sorter-btn sorter-btn-primary"
          disabled={!folder || busy}
          onClick={() => void runScan()}
        >
          {busy ? "Scanning…" : "Scan"}
        </button>
        <button
          type="button"
          className="sorter-btn"
          disabled={!folder || busy}
          onClick={() => void sorterOpenReview()}
          aria-label="Open the review window"
        >
          Review
        </button>
        <button
          type="button"
          className="sorter-btn sorter-btn-quiet"
          disabled={!folder || busy}
          onClick={() => void sorterOpenReview("cleanup")}
          aria-label="Open Clean Up in the review window"
        >
          Clean up
        </button>
        <button
          type="button"
          className="sorter-btn sorter-btn-quiet"
          disabled={!canUndo || busy}
          onClick={() => void undoLast()}
          aria-label="Undo the last sort batch"
        >
          <UndoIcon size={12} aria-hidden="true" />
          <span>Undo last</span>
        </button>
      </div>
    </div>
  );
}
