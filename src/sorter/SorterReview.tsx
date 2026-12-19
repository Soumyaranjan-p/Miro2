import { useCallback, useEffect, useRef, useState, type KeyboardEvent } from "react";

import {
  isTauri,
  onSorterReviewOpen,
  sorterApply,
  sorterCloseReview,
  sorterScan,
  sorterState,
  sorterUndo,
} from "../ipc/client";
import type { SorterPlanRow } from "../ipc/types";
import { ArrowRightIcon, CloseIcon, SorterIcon, UndoIcon } from "../ui/icons";
import { CleanupView } from "./CleanupView";
import { RulesView } from "./RulesView";
import "./SorterReview.css";

type ReviewTab = "sort" | "cleanup" | "rules";

function initialTab(): ReviewTab {
  const value = new URLSearchParams(window.location.search).get("tab");
  return value === "cleanup" || value === "rules" ? value : "sort";
}

/**
 * Sorter review window (`?view=sorter-review`), opened like the layout
 * chooser's standalone window. One row per planned move: old name, new
 * name, destination folder. Nothing has moved yet: Sort applies exactly
 * the checked rows, and Undo puts a whole batch back.
 *
 * Keyboard: Tab reaches each row's checkbox; ArrowUp/ArrowDown move
 * between rows; Space toggles the focused row (native checkbox); Enter
 * sorts the checked rows.
 */

type Phase =
  | { kind: "loading" }
  | { kind: "ready" }
  | { kind: "applying" }
  | { kind: "error"; text: string };

export function SorterReview() {
  const [tab, setTab] = useState<ReviewTab>(() => initialTab());
  const [folder, setFolder] = useState<string | null>(null);
  const [rows, setRows] = useState<SorterPlanRow[]>([]);
  const [checked, setChecked] = useState<Set<string>>(new Set());
  const [phase, setPhase] = useState<Phase>({ kind: "loading" });
  const [notice, setNotice] = useState<string | null>(null);
  const [lastBatchId, setLastBatchId] = useState<string | null>(null);
  const checkRefs = useRef<Array<HTMLInputElement | null>>([]);

  const load = useCallback(async () => {
    setPhase({ kind: "loading" });
    try {
      const state = await sorterState();
      setLastBatchId(state.lastBatchId);
      const target = state.folder;
      setFolder(target);
      if (!target) {
        setRows([]);
        setPhase({ kind: "ready" });
        return;
      }
      const result = await sorterScan(target);
      setRows(result.rows);
      // Only ordinary rows start checked: files that need a second look and
      // exact duplicates are opt-in, so Sort never sweeps them up by default.
      setChecked(
        new Set(
          result.rows
            .filter((r) => !r.needsReview && !r.isDuplicate)
            .map((r) => r.id),
        ),
      );
      setPhase({ kind: "ready" });
    } catch (error) {
      setPhase({ kind: "error", text: String(error) });
    }
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  // In Tauri the window loads this route once at startup and is reused;
  // each Review / Clean up click emits this event so the page switches tab
  // and re-reads the folder from disk instead of showing a stale scan.
  useEffect(() => {
    if (!isTauri) return;
    let cancelled = false;
    let stop: (() => void) | null = null;
    void onSorterReviewOpen((nextTab) => {
      setTab(nextTab);
      setNotice(null);
      void load();
    }).then((unlisten) => {
      if (cancelled) unlisten();
      else stop = unlisten;
    });
    return () => {
      cancelled = true;
      stop?.();
    };
  }, [load]);

  const selected = rows.filter((r) => checked.has(r.id));

  const toggle = (id: string) => {
    setChecked((current) => {
      const next = new Set(current);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  };

  const selectAll = () => setChecked(new Set(rows.map((r) => r.id)));
  const selectNone = () => setChecked(new Set());

  const sort = async () => {
    if (selected.length === 0 || phase.kind === "applying") return;
    setPhase({ kind: "applying" });
    setNotice(null);
    try {
      const result = await sorterApply(selected);
      const movedIds = new Set(result.moved.map((r) => r.id));
      setRows((current) => current.filter((r) => !movedIds.has(r.id)));
      setChecked((current) => {
        const next = new Set(current);
        for (const id of movedIds) next.delete(id);
        return next;
      });
      setLastBatchId(result.batchId);
      const parts: string[] = [
        `Sorted ${result.moved.length} file${result.moved.length === 1 ? "" : "s"}.`,
      ];
      if (result.errors.length > 0) parts.push(`Problems: ${result.errors.join(" ")}`);
      setNotice(parts.join(" "));
      setPhase({ kind: "ready" });
    } catch (error) {
      setPhase({ kind: "error", text: String(error) });
    }
  };

  const undoLast = async () => {
    setNotice(null);
    try {
      const errors = await sorterUndo({});
      setLastBatchId(null);
      setNotice(
        errors.length > 0
          ? errors.join(" ")
          : "Undone. The last batch is back where it was.",
      );
      if (errors.length === 0) await load();
    } catch (error) {
      setNotice(String(error));
    }
  };

  const close = async () => {
    if (isTauri) {
      // The window is created once at startup (tauri.conf.json) and
      // reused, so closing hides it instead of destroying it; the
      // native close box is intercepted on the Rust side the same way.
      try {
        await sorterCloseReview();
        return;
      } catch {
        // Fall through to the browser close below.
      }
    }
    window.close();
  };

  const onListKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.key === "Enter") {
      event.preventDefault();
      void sort();
      return;
    }
    if (event.key !== "ArrowDown" && event.key !== "ArrowUp") return;
    const target = event.target as HTMLElement;
    const index = checkRefs.current.findIndex((el) => el === target);
    if (index < 0) return;
    event.preventDefault();
    const next =
      event.key === "ArrowDown"
        ? Math.min(checkRefs.current.length - 1, index + 1)
        : Math.max(0, index - 1);
    checkRefs.current[next]?.focus();
  };

  const needsReviewCount = rows.filter((r) => r.needsReview).length;
  const duplicateCount = rows.filter((r) => r.isDuplicate).length;
  const busy = phase.kind === "loading" || phase.kind === "applying";

  const tabRefs = useRef<Array<HTMLButtonElement | null>>([]);
  const TABS: [ReviewTab, string][] = [
    ["sort", "Sort"],
    ["cleanup", "Clean Up"],
    ["rules", "Rules"],
  ];
  const onTabKeyDown = (event: KeyboardEvent<HTMLElement>) => {
    if (event.key !== "ArrowRight" && event.key !== "ArrowLeft") return;
    const index = TABS.findIndex(([id]) => id === tab);
    const next =
      event.key === "ArrowRight"
        ? (index + 1) % TABS.length
        : (index - 1 + TABS.length) % TABS.length;
    event.preventDefault();
    setTab(TABS[next][0]);
    tabRefs.current[next]?.focus();
  };

  return (
    <div className="sr-root">
      <header className="sr-head">
        <span className="sr-head-icon" aria-hidden="true">
          <SorterIcon size={16} />
        </span>
        <div className="sr-head-text">
          <h1 className="sr-title">Review the sort</h1>
          <p className="sr-sub" title={folder ?? undefined}>
            {folder
              ? folder
              : "Nothing has moved yet. Check each rename, then Sort."}
          </p>
        </div>
        <button
          type="button"
          className="sr-icon-btn"
          onClick={() => void close()}
          aria-label="Close the review window"
        >
          <CloseIcon size={14} />
        </button>
      </header>

      <nav
        className="sr-tabs"
        role="tablist"
        aria-label="Review sections"
        onKeyDown={onTabKeyDown}
      >
        {TABS.map(([id, label], i) => (
          <button
            key={id}
            ref={(el) => {
              tabRefs.current[i] = el;
            }}
            type="button"
            role="tab"
            id={`sr-tab-${id}`}
            aria-selected={tab === id}
            aria-controls={`sr-panel-${id}`}
            tabIndex={tab === id ? 0 : -1}
            className="sr-tab"
            data-active={tab === id ? "true" : undefined}
            onClick={() => setTab(id)}
          >
            {label}
            {id === "sort" && rows.length > 0 && (
              <span className="sr-tab-count tnum">{rows.length}</span>
            )}
          </button>
        ))}
      </nav>

      {notice && (
        <p className="sr-notice" role="status">
          {notice}
        </p>
      )}
      {phase.kind === "error" && tab === "sort" && (
        <p className="sr-notice sr-notice-error" role="alert">
          {phase.text}
        </p>
      )}

      {tab === "cleanup" ? (
        <div role="tabpanel" id="sr-panel-cleanup" aria-labelledby="sr-tab-cleanup">
          <CleanupView folder={folder} onNotice={setNotice} />
        </div>
      ) : tab === "rules" ? (
        <div role="tabpanel" id="sr-panel-rules" aria-labelledby="sr-tab-rules">
          <RulesView folder={folder} onNotice={setNotice} />
        </div>
      ) : (
        <>
      <main className="sr-main" role="tabpanel" id="sr-panel-sort" aria-labelledby="sr-tab-sort">
        {phase.kind === "loading" ? (
          <p className="sr-empty" role="status">
            Scanning the folder…
          </p>
        ) : !folder ? (
          <div className="sr-empty">
            <p className="sr-empty-title">No folder chosen yet</p>
            <p className="sr-empty-hint">
              Open the Sorter page in the notch, choose a folder, then come
              back here to review the plan.
            </p>
          </div>
        ) : rows.length === 0 ? (
          <div className="sr-empty">
            <p className="sr-empty-title">Nothing to sort</p>
            <p className="sr-empty-hint">
              {notice
                ? "The sorted files are in their new folders. Undo brings the last batch back."
                : "Every file in this folder is already sorted, or was skipped."}
            </p>
          </div>
        ) : (
          <>
          <div className="sr-summary">
            <p className="sr-summary-text tnum" role="status">
              {rows.length} file{rows.length === 1 ? "" : "s"} found
              {needsReviewCount > 0 ? ` · ${needsReviewCount} need${needsReviewCount === 1 ? "s" : ""} review` : ""}
              {duplicateCount > 0 ? ` · ${duplicateCount} duplicate${duplicateCount === 1 ? "" : "s"}` : ""}
              {` · ${selected.length} selected`}
            </p>
            <span className="sr-summary-actions">
              <button type="button" className="sr-btn sr-btn-quiet sr-btn-small" onClick={selectAll} disabled={busy}>
                Select all
              </button>
              <button type="button" className="sr-btn sr-btn-quiet sr-btn-small" onClick={selectNone} disabled={busy || selected.length === 0}>
                Select none
              </button>
            </span>
          </div>
          <div
            className="sr-list"
            role="group"
            aria-label="Planned moves"
            onKeyDown={onListKeyDown}
          >
            <div className="sr-cols" aria-hidden="true">
              <span className="sr-col-check" />
              <span>Current name</span>
              <span />
              <span>New name</span>
              <span>Goes to</span>
            </div>
            {rows.map((row, i) => (
              <div
                key={row.id}
                className="sr-row"
                data-review={row.needsReview ? "true" : undefined}
                data-duplicate={row.isDuplicate ? "true" : undefined}
              >
                <input
                  ref={(el) => {
                    checkRefs.current[i] = el;
                  }}
                  type="checkbox"
                  className="sr-check"
                  checked={checked.has(row.id)}
                  onChange={() => toggle(row.id)}
                  aria-label={`Sort ${row.oldName} to ${row.newName} in ${row.folder}`}
                />
                <span className="sr-old" title={row.oldPath}>
                  {row.oldName}
                </span>
                <span className="sr-arrow" aria-hidden="true">
                  <ArrowRightIcon size={13} />
                </span>
                <span className="sr-new" title={row.destPath}>
                  {row.newName}
                </span>
                <span className="sr-folder">
                  {row.folder}
                  {row.needsReview && (
                    <span className="sr-badge sr-badge-review">Needs review</span>
                  )}
                  {row.isDuplicate && (
                    <span className="sr-badge sr-badge-dup">Duplicate</span>
                  )}
                </span>
              </div>
            ))}
          </div>
          </>
        )}
      </main>

      <footer className="sr-foot">
        <button
          type="button"
          className="sr-btn sr-btn-primary"
          disabled={selected.length === 0 || busy || !folder}
          onClick={() => void sort()}
        >
          {phase.kind === "applying"
            ? "Sorting…"
            : `Sort ${selected.length} file${selected.length === 1 ? "" : "s"}`}
        </button>
        <button
          type="button"
          className="sr-btn"
          disabled={!lastBatchId || busy}
          onClick={() => void undoLast()}
        >
          <UndoIcon size={13} aria-hidden="true" />
          <span>Undo last batch</span>
        </button>
        <button
          type="button"
          className="sr-btn sr-btn-quiet"
          disabled={busy || !folder}
          onClick={() => void load()}
        >
          Rescan
        </button>
        <span className="sr-foot-hint">
          Arrow keys move, Space toggles, Enter sorts.
        </span>
      </footer>
        </>
      )}
    </div>
  );
}

