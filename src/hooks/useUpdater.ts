import { useEffect } from "react";

import { checkForUpdate, startAutoUpdater, stopAutoUpdater } from "../services/updater";

/**
 * Runs the auto update checks: first check 10 s after mount, then every
 * 6 h. Mount this only from the main notch view. The layout chooser is a
 * separate branch in App.tsx and never mounts it.
 *
 * Strict Mode mounts, unmounts and remounts once in development. The
 * cleanup stops the timers and drops any in-flight result, and the
 * service treats a second start while running as a no-op, so there is
 * still only one check.
 */
export function useUpdater(): void {
  useEffect(() => {
    startAutoUpdater();
    return () => stopAutoUpdater();
  }, []);
}

/**
 * Check right now, outside the 10 s / 6 h schedule. Returns a promise
 * that resolves when the check settles. It never rejects.
 */
export function checkNow(): Promise<void> {
  return checkForUpdate();
}
