import { useCallback, useEffect, useState } from "react";

import {
  sorterApply,
  sorterCleanupScan,
  sorterUndo,
} from "../ipc/client";
import type { CleanupResult, SorterPlanRow } from "../ipc/types";
import { UndoIcon } from "../ui/icons";

/**
 * Clean Up (Phase 3): grouped candidates with sizes and ages. Nothing is
 * deleted anywhere in the Sorter: checking a row and pressing the button
 * moves it to "Review for deletion" inside the same folder, recorded in
 * history, so Undo puts it back.
 */

function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  const units = ["KB", "MB", "GB", "TB"];
  let value = bytes / 1024;
  let unit = units[0];
  for (let i = 1; i < units.length && value >= 1024; i += 1) {
    value /= 1024;
    unit = units[i];
  }
  return `${value >= 10 ? Math.round(value) : value.toFixed(1)} ${unit}`;
}

function ageText(modifiedMs: number): string {
  const days = Math.floor((Date.now() - modifiedMs) / 86_400_000);
  if (days <= 0) return "today";
  if (days === 1) return "1 day old";
  if (days < 30) return `${days} days old`;
  if (days < 365) return `${Math.floor(days / 30)} months old`;
  return `${(days / 365).toFixed(1).replace(/\.0$/, "")} years old`;
}

export function CleanupView({
  folder,
  onNotice,
}: {
  folder: string | null;
  onNotice: (text: string | null) => void;
}) {
  const [result, setResult] = useState<CleanupResult | null>(null);
  const [checked, setChecked] = useState<Set<string>>(new Set());
  const [busy, setBusy] = useState(false);
  const [movedBatch, setMovedBatch] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(async () => {
    if (!folder) return;
    setBusy(true);
    setError(null);
    try {
      const scanned = await sorterCleanupScan(folder);
      setResult(scanned);
      // Nothing starts checked: moving files to the review folder is opt-in,
      // so a glance never becomes a bulk move by accident.
      setChecked(new Set());
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }, [folder]);

  useEffect(() => {
    void load();
  }, [load]);

  const toggle = (id: string) =>
    setChecked((current) => {
      const next = new Set(current);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });

  const toggleGroup = (ids: string[]) => {
    setChecked((current) => {
      const next = new Set(current);
      const allChecked = ids.every((id) => next.has(id));
      for (const id of ids) {
        if (allChecked) next.delete(id);
        else next.add(id);
      }
      return next;
    });
  };

  const selected: SorterPlanRow[] = (result?.groups ?? []).flatMap((g) =>
    g.rows.filter((r) => checked.has(r.id)),
  );

  const move = async () => {
    if (selected.length === 0 || busy) return;
    setBusy(true);
    setError(null);
    onNotice(null);
    try {
      const outcome = await sorterApply(selected);
      const movedIds = new Set(outcome.moved.map((r) => r.id));
      setResult((current) =>
        current
          ? {
              ...current,
              groups: current.groups
                .map((g) => ({
                  ...g,
                  rows: g.rows.filter((r) => !movedIds.has(r.id)),
                }))
                .filter((g) => g.rows.length > 0),
            }
          : current,
      );
      setMovedBatch(outcome.moved.length > 0);
      onNotice(
        `Moved ${outcome.moved.length} file${outcome.moved.length === 1 ? "" : "s"} to Review for deletion. Nothing was deleted.` +
          (outcome.errors.length > 0 ? ` Problems: ${outcome.errors.join(" ")}` : ""),
      );
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  };

  const undo = async () => {
    setBusy(true);
    try {
      const errors = await sorterUndo({});
      setMovedBatch(false);
      onNotice(
        errors.length > 0
          ? errors.join(" ")
          : "Undone. The files are back where they were.",
      );
      if (errors.length === 0) await load();
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  };

  if (!folder) {
    return (
      <div className="sr-empty">
        <p className="sr-empty-title">No folder chosen yet</p>
        <p className="sr-empty-hint">
          Open the Sorter page in the notch, choose a folder, then come back
          here to clean it up.
        </p>
      </div>
    );
  }

  const total = (result?.groups ?? []).reduce((n, g) => n + g.rows.length, 0);

  return (
    <div className="sr-view">
      <div className="sr-main sr-main-view">
        {error && (
          <p className="sr-notice sr-notice-error" role="alert">
            {error}
          </p>
        )}
        {busy && result === null ? (
          <p className="sr-empty" role="status">
            Looking for files to clean up…
          </p>
        ) : total === 0 ? (
          <div className="sr-empty">
            <p className="sr-empty-title">Nothing to clean up</p>
            <p className="sr-empty-hint">
              No old installers, old screenshots, untouched or very large
              files in this folder.
            </p>
          </div>
        ) : (
          (result?.groups ?? []).map((group) => (
            <section key={group.id} className="sr-group" aria-label={group.label}>
              <h2 className="sr-group-title">
                {group.label}
                <span className="sr-group-count tnum">{group.rows.length}</span>
                <button
                  type="button"
                  className="sr-btn sr-btn-quiet sr-btn-small sr-group-select"
                  onClick={() => toggleGroup(group.rows.map((r) => r.id))}
                  aria-label={`${
                    group.rows.every((r) => checked.has(r.id))
                      ? "Clear selection in"
                      : "Select all in"
                  } ${group.label}`}
                >
                  {group.rows.every((r) => checked.has(r.id))
                    ? "Clear"
                    : "Select all"}
                </button>
              </h2>
              {group.rows.map((row) => (
                <div key={row.id} className="sr-row sr-clean-row">
                  <input
                    type="checkbox"
                    className="sr-check"
                    checked={checked.has(row.id)}
                    onChange={() => toggle(row.id)}
                    aria-label={`Select ${row.oldName} for the review folder`}
                  />
                  <span className="sr-old sr-clean-name" title={row.oldPath}>
                    {row.oldName}
                  </span>
                  <span className="sr-clean-meta tnum">
                    {formatBytes(row.sizeBytes)}
                  </span>
                  <span className="sr-clean-meta">{ageText(row.modifiedMs)}</span>
                  <span className="sr-clean-reason">{row.reason}</span>
                </div>
              ))}
            </section>
          ))
        )}
      </div>
      <footer className="sr-foot">
        <button
          type="button"
          className="sr-btn sr-btn-primary"
          disabled={selected.length === 0 || busy}
          onClick={() => void move()}
        >
          {busy ? "Working…" : `Move ${selected.length} to review folder`}
        </button>
        <button
          type="button"
          className="sr-btn"
          disabled={!movedBatch || busy}
          onClick={() => void undo()}
        >
          <UndoIcon size={13} aria-hidden="true" />
          <span>Undo</span>
        </button>
        <button
          type="button"
          className="sr-btn sr-btn-quiet"
          disabled={busy}
          onClick={() => void load()}
        >
          Rescan
        </button>
        <span className="sr-foot-hint">Moves, never deletes.</span>
      </footer>
    </div>
  );
}
