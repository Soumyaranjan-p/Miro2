import { useCallback, useEffect, useRef, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { LogicalSize } from "@tauri-apps/api/dpi";

import {
  GAP,
  LAYOUTS,
  layoutById,
  type Layout,
} from "./layouts";
import {
  applyLayout,
  focusWindow,
  isTauri,
  listWindows,
  raiseWindow,
  restoreLayout,
  type OpenWindow,
} from "../ipc/client";
import "./LayoutChooser.css";

/** Last-used layout id, kept across panel opens. */
const STORAGE_KEY = "miro.layout.last";

type Status = { tone: "ok" | "warn" | "error" | "busy"; text: string };

/** Emoji stand-ins for a window icon. The real .exe icon is not exposed by the
 * webview, so each known app gets a recognisable glyph and everything else
 * gets the app's own initial. */
const GLYPHS: [RegExp, string][] = [
  [/chrome|msedge|firefox|brave|opera|vivaldi/, "🌐"],
  [/code|devenv|webstorm|idea|sublime|notepad/, "📝"],
  [/terminal|powershell|cmd|windowsterminal|\bwt\b/, "＞_"],
  [/vlc|mpv|wmplayer|spotify|music/, "🎵"],
  [/explorer/, "📁"],
  [/discord|slack|telegram|whatsapp/, "💬"],
  [/figma|photoshop|illustrator|paint|gimp/, "🎨"],
  [/steam|game/, "🎮"],
];

function appName(window: OpenWindow): string {
  return window.process.replace(/\.exe$/i, "") || "App";
}

function appGlyph(window: OpenWindow): string {
  const process = window.process.toLowerCase();
  for (const [pattern, glyph] of GLYPHS) {
    if (pattern.test(process)) return glyph;
  }
  const initial = appName(window).charAt(0).toUpperCase();
  return initial || "▣";
}

function errorText(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

/** `embed` fits the panel inside an existing surface (the notch page) instead
 * of sizing the native window to it. */
export function LayoutChooser({ embed = false }: { embed?: boolean }) {
  const [windows, setWindows] = useState<OpenWindow[]>([]);
  const [selected, setSelected] = useState<number | null>(null);
  const [lastApplied, setLastApplied] = useState<string | null>(() => {
    try {
      return localStorage.getItem(STORAGE_KEY);
    } catch {
      return null;
    }
  });
  const [status, setStatus] = useState<Status | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);

  const rootRef = useRef<HTMLDivElement>(null);
  const windowsRef = useRef<OpenWindow[]>([]);
  windowsRef.current = windows;
  const lastAppliedRef = useRef<string | null>(lastApplied);
  lastAppliedRef.current = lastApplied;
  const dragFrom = useRef<number | null>(null);
  const dragging = useRef(false);

  /** Keep the shelf order; add new windows at the end and drop closed ones. */
  const refresh = useCallback(async () => {
    if (dragging.current) return;
    try {
      const list = await listWindows();
      setWindows((previous) => {
        const byHwnd = new Map(list.map((item) => [item.hwnd, item]));
        const kept = previous
          .filter((item) => byHwnd.has(item.hwnd))
          .map((item) => byHwnd.get(item.hwnd) as OpenWindow);
        const keptIds = new Set(kept.map((item) => item.hwnd));
        const added = list.filter((item) => !keptIds.has(item.hwnd));
        return [...kept, ...added].slice(0, 4);
      });
      setLoadError(null);
    } catch (error) {
      setLoadError(errorText(error));
    }
  }, []);

  // Refresh when the panel opens, then every 2 seconds while it stays open.
  useEffect(() => {
    void refresh();
    const timer = window.setInterval(() => void refresh(), 2000);
    const onFocus = () => void refresh();
    window.addEventListener("focus", onFocus);
    return () => {
      window.clearInterval(timer);
      window.removeEventListener("focus", onFocus);
    };
  }, [refresh]);

  // A window that closed must not stay selected.
  useEffect(() => {
    if (selected !== null && !windows.some((item) => item.hwnd === selected)) {
      setSelected(null);
    }
  }, [windows, selected]);

  // The panel must never be clipped by the window it lives in: measure it and
  // ask the native window to be that size.
  useEffect(() => {
    if (!isTauri || embed) return;
    const panel = rootRef.current;
    if (!panel) return;

    let frame = 0;
    let lastSize = "";

    const fit = () => {
      cancelAnimationFrame(frame);
      frame = requestAnimationFrame(() => {
        const rect = panel.getBoundingClientRect();
        const width = Math.ceil(rect.width) + 2;
        const height = Math.ceil(rect.height) + 2;
        const key = `${width}x${height}`;
        if (key === lastSize) return;
        lastSize = key;
        void getCurrentWindow()
          .setSize(new LogicalSize(width, height))
          .catch(() => {});
      });
    };

    const observer = new ResizeObserver(fit);
    observer.observe(panel);
    fit();
    void document.fonts.ready.then(fit);

    return () => {
      observer.disconnect();
      cancelAnimationFrame(frame);
    };
  }, [embed]);

  const apply = useCallback(async (layout: Layout, order: OpenWindow[]) => {
    setStatus({ tone: "busy", text: "Moving windows…" });
    setLastApplied(layout.id);
    try {
      localStorage.setItem(STORAGE_KEY, layout.id);
    } catch {
      // Storage can be unavailable; the highlight still works this session.
    }

    try {
      // The backend tiles in z-order. Raise the shelf from the last slot to
      // the first, so tile one becomes the front window and takes pane one.
      for (const item of [...order].reverse()) {
        await raiseWindow(item.hwnd);
      }

      const outcome = await applyLayout(
        layout.rects.map((rect) => ({ ...rect })),
        GAP,
      );
      const expected = Math.min(layout.rects.length, order.length);

      if (outcome.moved === 0) {
        setStatus({
          tone: "error",
          text:
            outcome.found === 0
              ? "No windows found to tile."
              : "No windows could be moved.",
        });
        return;
      }

      if (outcome.moved < expected) {
        const missing = order
          .slice(outcome.moved, expected)
          .map((item) => appName(item));
        setStatus({
          tone: "warn",
          text: `${missing.join(", ")}: could not be placed.`,
        });
        return;
      }

      if (outcome.unfit && outcome.unfit.length > 0) {
        setStatus({
          tone: "warn",
          text: `${outcome.unfit.join(", ")}: too big for its tile — grid adjusted as far as it can go.`,
        });
        return;
      }

      setStatus({
        tone: "ok",
        text: `${outcome.moved} window${outcome.moved === 1 ? "" : "s"} tiled.`,
      });
    } catch (error) {
      setStatus({ tone: "error", text: errorText(error) });
    }
  }, []);

  const selectWindow = useCallback(async (item: OpenWindow) => {
    setSelected(item.hwnd);
    try {
      await focusWindow(item.hwnd);
    } catch (error) {
      setStatus({
        tone: "error",
        text: `${appName(item)}: ${errorText(error)}`,
      });
    }
  }, []);

  const moveTile = useCallback(
    (from: number, to: number) => {
      if (from === to) return;
      const current = windowsRef.current;
      if (from < 0 || from >= current.length || to < 0 || to >= current.length) {
        return;
      }
      const next = [...current];
      const [moved] = next.splice(from, 1);
      next.splice(to, 0, moved);
      setWindows(next);

      const layout = layoutById(lastAppliedRef.current);
      if (layout) void apply(layout, next);
    },
    [apply],
  );

  const onRestore = useCallback(async () => {
    setStatus({ tone: "busy", text: "Restoring windows…" });
    try {
      const count = await restoreLayout();
      setStatus({
        tone: "ok",
        text: `${count} window${count === 1 ? "" : "s"} restored.`,
      });
    } catch (error) {
      setStatus({ tone: "error", text: errorText(error) });
    }
  }, []);

  return (
    <div className={embed ? "lc-root lc-embed" : "lc-root"} ref={rootRef}>
      <div className="lc-panel">
        <section className="lc-shelf" aria-label="Open windows">
          {windows.length === 0 ? (
            <p className="lc-empty">No windows found</p>
          ) : (
            windows.map((item, index) => (
              <button
                key={item.hwnd}
                type="button"
                className="lc-app"
                draggable
                data-selected={selected === item.hwnd || undefined}
                title={item.title || appName(item)}
                aria-label={`${appName(item)}: ${item.title || appName(item)}`}
                onClick={() => void selectWindow(item)}
                onDragStart={(event) => {
                  dragging.current = true;
                  dragFrom.current = index;
                  event.dataTransfer.effectAllowed = "move";
                  event.dataTransfer.setData("text/plain", String(item.hwnd));
                }}
                onDragOver={(event) => {
                  event.preventDefault();
                  event.dataTransfer.dropEffect = "move";
                }}
                onDrop={(event) => {
                  event.preventDefault();
                  const from = dragFrom.current;
                  dragFrom.current = null;
                  dragging.current = false;
                  if (from !== null) void moveTile(from, index);
                }}
                onDragEnd={() => {
                  dragFrom.current = null;
                  dragging.current = false;
                }}
              >
                <span className="lc-app-glyph" aria-hidden="true">
                  {appGlyph(item)}
                </span>
              </button>
            ))
          )}
        </section>

        <div className="lc-head">
          <h2 className="lc-title">Layouts</h2>
        </div>

        <div className="lc-body">
          <div className="lc-grid">
            {LAYOUTS.map((layout) => (
              <button
                key={layout.id}
                type="button"
                className="lc-thumb"
                title={layout.name}
                aria-label={layout.name}
                data-active={lastApplied === layout.id || undefined}
                onClick={() => void apply(layout, windowsRef.current)}
              >
                <span className="lc-canvas">
                  {layout.rects.map((rect, index) => {
                    const item = windows[index];
                    return (
                      <span
                        key={index}
                        className="lc-cell"
                        style={{
                          left: `${rect.x * 100}%`,
                          top: `${rect.y * 100}%`,
                          width: `${rect.w * 100}%`,
                          height: `${rect.h * 100}%`,
                        }}
                      >
                        {item && (
                          <span className="lc-cell-glyph" aria-hidden="true">
                            {appGlyph(item)}
                          </span>
                        )}
                      </span>
                    );
                  })}
                </span>
              </button>
            ))}
          </div>

          <button type="button" className="lc-restore" onClick={() => void onRestore()}>
            Restore
          </button>
        </div>

        {(status || loadError) && (
          <p
            className="lc-status"
            data-tone={status?.tone ?? "error"}
            role="status"
          >
            {status?.text ?? loadError}
          </p>
        )}
      </div>
    </div>
  );
}

export default LayoutChooser;
