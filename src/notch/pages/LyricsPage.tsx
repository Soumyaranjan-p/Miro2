import { useMemo } from "react";

import { useModel } from "../../app/model";
import { EmptyState } from "./EmptyState";

/**
 * Lyrics: the karaoke window for the player's 60px body — previous (dim),
 * current (bright), next (dim). The box is the height it is given; when the
 * active line needs a second row it takes it, and the dim next slot falls
 * out of the box rather than the line being cut with an ellipsis. Only the
 * current line is announced, so a screen reader reads the lyric and not the
 * whole window.
 */
export function LyricsPage() {
  const { snapshot } = useModel();
  const { lyrics, media } = snapshot;
  const lines = lyrics.lines ?? [];

  // The active line is the last one whose timestamp is at or before the
  // current position. Depending on the primitive `positionMs` (not the `media`
  // object) makes React recompute on every poll tick.
  const activeIndex = useMemo(() => {
    const list = lyrics.lines ?? [];
    if (!media || list.length === 0) return 0;
    let index = 0;
    list.forEach((line, position) => {
      if (line.atMs <= media.positionMs) index = position;
    });
    return index;
  }, [lyrics.lines, media?.positionMs]);

  if (lyrics.status !== "ready" || lines.length === 0) {
    const none = lyrics.status === "empty";
    return (
      <EmptyState
        title={none ? "No synced lyrics" : "No lyrics yet"}
        hint={
          none
            ? "This track has no lyrics to follow."
            : "Synced lyrics appear once this track has them."
        }
      />
    );
  }

  // Always render exactly three slots: previous (dim), active (bright),
  // next (dim). Clamp so the first and last lines stay centred.
  const last = lines.length - 1;
  const index = Math.max(0, Math.min(activeIndex, last));

  return (
    <div className="lyrics-container" role="group" aria-label="Lyrics">
      <div className="lyric-line lyric-line--dim" aria-hidden="true">
        {index > 0 ? lines[index - 1].text : "\u00A0"}
      </div>
      <div className="lyric-line lyric-line--active">{lines[index].text}</div>
      <div className="lyric-line lyric-line--dim" aria-hidden="true">
        {index < last ? lines[index + 1].text : "\u00A0"}
      </div>
      <span className="sr-only" aria-live="polite">
        {lines[index].text}
      </span>
    </div>
  );
}
