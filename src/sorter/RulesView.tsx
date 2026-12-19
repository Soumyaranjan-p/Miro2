import { useCallback, useEffect, useMemo, useState } from "react";

import {
  sorterRulesGet,
  sorterRulesSet,
  sorterScan,
} from "../ipc/client";
import type { RuleSubfolder, SorterPlanRow, UserRule } from "../ipc/types";
import { CloseIcon, PlusIcon } from "../ui/icons";

/**
 * Rules (Phase 3): plain-language rules in the user's own words. A rule
 * matches when the word appears in the file name (or its document type is
 * the chosen one); matching files go to the chosen folder, optionally
 * under a year, month or sender subfolder. Rules run before the built-in
 * classifier. The live preview lists which files from the current scan
 * each rule would catch, by name and type.
 */

const DOC_TYPES: { id: string; label: string }[] = [
  { id: "", label: "Any type" },
  { id: "invoice", label: "Invoices" },
  { id: "bank_statement", label: "Bank statements" },
  { id: "receipt", label: "Receipts" },
  { id: "travel_ticket", label: "Travel tickets" },
  { id: "resume", label: "Resumes" },
  { id: "screenshot", label: "Screenshots" },
  { id: "installer", label: "Installers" },
  { id: "other", label: "Other" },
];

const SUBFOLDERS: { id: RuleSubfolder; label: string }[] = [
  { id: "none", label: "No subfolder" },
  { id: "year", label: "By year" },
  { id: "month", label: "By month" },
  { id: "sender", label: "By sender" },
];

const EMPTY: UserRule = {
  id: "",
  name: "",
  keyword: "",
  docType: "",
  folder: "",
  subfolder: "none",
};

function describe(rule: UserRule): string {
  const bits: string[] = [];
  if (rule.keyword.trim()) bits.push(`files mentioning “${rule.keyword.trim()}”`);
  const typeLabel = DOC_TYPES.find((t) => t.id === rule.docType)?.label;
  if (rule.docType && typeLabel) bits.push(typeLabel.toLowerCase());
  const sub =
    rule.subfolder === "none"
      ? ""
      : `, under a ${rule.subfolder} subfolder`;
  return `${bits.join(" and ") || "everything"} go to ${rule.folder || "…"}${sub}`;
}

function catches(rule: UserRule, rows: SorterPlanRow[]): SorterPlanRow[] {
  const keyword = rule.keyword.trim().toLowerCase();
  return rows.filter((row) => {
    if (rule.docType && row.docType !== rule.docType) return false;
    if (!keyword) return true;
    return (
      row.oldName.toLowerCase().includes(keyword) ||
      row.reason.toLowerCase().includes(keyword)
    );
  });
}

export function RulesView({
  folder,
  onNotice,
}: {
  folder: string | null;
  onNotice: (text: string | null) => void;
}) {
  const [rules, setRules] = useState<UserRule[]>([]);
  const [draft, setDraft] = useState<UserRule>({ ...EMPTY });
  const [editingId, setEditingId] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [sample, setSample] = useState<SorterPlanRow[]>([]);
  const [loading, setLoading] = useState(true);

  const load = useCallback(async () => {
    setLoading(true);
    try {
      setRules(await sorterRulesGet());
    } catch (e) {
      setError(String(e));
    }
    if (folder) {
      try {
        const scanned = await sorterScan(folder);
        setSample(scanned.rows);
      } catch {
        setSample([]);
      }
    }
    setLoading(false);
  }, [folder]);

  useEffect(() => {
    void load();
  }, [load]);

  const draftMatches = useMemo(
    () => catches(draft, sample).slice(0, 4),
    [draft, sample],
  );

  const save = async (next: UserRule[]) => {
    setError(null);
    try {
      await sorterRulesSet(next);
      setRules(next);
      onNotice("Rules saved. They apply from the next scan.");
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  };

  const submitDraft = () => {
    // A rule needs a word or a type: with neither it would match everything.
    if (!draft.keyword.trim() && !draft.docType) return;
    const rule: UserRule = {
      ...draft,
      id: editingId ?? `r-${Date.now()}`,
      name: draft.name.trim() || describe(draft),
    };
    const next = editingId
      ? rules.map((r) => (r.id === editingId ? rule : r))
      : [...rules, rule];
    void save(next).then(() => {
      setDraft({ ...EMPTY });
      setEditingId(null);
    });
  };

  const startEdit = (rule: UserRule) => {
    setEditingId(rule.id);
    setDraft({ ...rule });
  };

  const remove = (id: string) => {
    void save(rules.filter((r) => r.id !== id));
    if (editingId === id) {
      setEditingId(null);
      setDraft({ ...EMPTY });
    }
  };

  const field = (
    label: string,
    control: React.ReactNode,
  ) => (
    <label className="sr-field">
      <span className="sr-field-label">{label}</span>
      {control}
    </label>
  );

  return (
    <div className="sr-view">
      <div className="sr-main sr-main-view">
        {error && (
          <p className="sr-notice sr-notice-error" role="alert">
            {error}
          </p>
        )}

        {loading ? (
          <p className="sr-empty" role="status">
            Loading your rules…
          </p>
        ) : rules.length === 0 ? (
          <p className="sr-empty-hint sr-rules-empty">
            No rules yet. Add one below, for example: files mentioning
            “cafe” go to Food Receipts, by month.
          </p>
        ) : (
          <ul className="sr-rule-list">
            {rules.map((rule) => {
              const hits = catches(rule, sample);
              return (
                <li key={rule.id} className="sr-rule">
                  <div className="sr-rule-main">
                    <p className="sr-rule-name">{rule.name || "Unnamed rule"}</p>
                    <p className="sr-rule-desc">{describe(rule)}</p>
                    <p className="sr-rule-preview">
                      {folder
                        ? hits.length > 0
                          ? `Would catch: ${hits
                              .slice(0, 3)
                              .map((h) => h.oldName)
                              .join(", ")}${hits.length > 3 ? ` and ${hits.length - 3} more` : ""}`
                          : "Would catch nothing in the current scan."
                        : "Choose a folder on the Sorter page to preview matches."}
                    </p>
                  </div>
                  <div className="sr-rule-actions">
                    <button
                      type="button"
                      className="sr-btn sr-btn-quiet"
                      onClick={() => startEdit(rule)}
                      aria-label={`Edit rule ${rule.name}`}
                    >
                      Edit
                    </button>
                    <button
                      type="button"
                      className="sr-icon-btn"
                      onClick={() => remove(rule.id)}
                      aria-label={`Delete rule ${rule.name}`}
                    >
                      <CloseIcon size={13} />
                    </button>
                  </div>
                </li>
              );
            })}
          </ul>
        )}

        <form
          className="sr-rule-form"
          onSubmit={(event) => {
            event.preventDefault();
            submitDraft();
          }}
        >
          <h2 className="sr-group-title">
            {editingId ? "Edit rule" : "Add a rule"}
          </h2>
          <div className="sr-form-grid">
            {field(
              "Name (optional)",
              <input
                className="sr-input"
                value={draft.name}
                onChange={(e) => setDraft({ ...draft, name: e.target.value })}
                placeholder="Cafe receipts"
              />,
            )}
            {field(
              "When a file mentions",
              <input
                className="sr-input"
                value={draft.keyword}
                onChange={(e) =>
                  setDraft({ ...draft, keyword: e.target.value })
                }
                placeholder="cafe"
              />,
            )}
            {field(
              "And is this type",
              <select
                className="sr-input"
                value={draft.docType}
                onChange={(e) =>
                  setDraft({ ...draft, docType: e.target.value })
                }
              >
                {DOC_TYPES.map((t) => (
                  <option key={t.id} value={t.id}>
                    {t.label}
                  </option>
                ))}
              </select>,
            )}
            {field(
              "Put it in folder",
              <input
                className="sr-input"
                value={draft.folder}
                onChange={(e) =>
                  setDraft({ ...draft, folder: e.target.value })
                }
                placeholder="Food Receipts"
                required
              />,
            )}
            {field(
              "Subfolder",
              <select
                className="sr-input"
                value={draft.subfolder}
                onChange={(e) =>
                  setDraft({
                    ...draft,
                    subfolder: e.target.value as RuleSubfolder,
                  })
                }
              >
                {SUBFOLDERS.map((s) => (
                  <option key={s.id} value={s.id}>
                    {s.label}
                  </option>
                ))}
              </select>,
            )}
          </div>
          <p className="sr-rule-preview" role="status" id="sr-rule-preview">
            {draft.folder || draft.keyword || draft.docType
              ? `Preview: ${describe(draft)}.` +
                (folder
                  ? draftMatches.length > 0
                    ? ` Catches ${draftMatches
                        .map((h) => h.oldName)
                        .join(", ")}.`
                    : " Catches nothing in the current scan yet."
                  : "")
              : "Add a word or choose a type, and a folder. A rule needs at least one of those."}
          </p>
          <div className="sr-form-actions">
            <button
              type="submit"
              className="sr-btn sr-btn-primary"
              disabled={!draft.keyword.trim() && !draft.docType}
              aria-describedby="sr-rule-preview"
            >
              <PlusIcon size={13} aria-hidden="true" />
              <span>{editingId ? "Save changes" : "Add rule"}</span>
            </button>
            {editingId && (
              <button
                type="button"
                className="sr-btn sr-btn-quiet"
                onClick={() => {
                  setEditingId(null);
                  setDraft({ ...EMPTY });
                }}
              >
                Cancel
              </button>
            )}
          </div>
        </form>
      </div>
    </div>
  );
}
