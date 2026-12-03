import { useMemo } from "react";

import { useModel } from "../../app/model";
import { EmptyState } from "./EmptyState";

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

  if (lyrics.status === "empty") {
    return (
      <div className="lyrics-container">
        <div className="lyric-line lyric-line--dim">No synced lyrics</div>
        <div className="lyric-line lyric-line--active">No synced lyrics</div>
        <div className="lyric-line lyric-line--dim">No synced lyrics</div>
      </div>
    );
  }

  if (lyrics.status !== "ready" || lines.length === 0) {
    return (
      <EmptyState
        title="No lyrics yet"
        hint="Synced lyrics appear once this track has them."
      />
    );
  }

  // Always render exactly three slots: previous (dim), active (bright),
  // next (dim). Clamp so the first and last lines stay centred.
  const last = lines.length - 1;
  const index = Math.max(0, Math.min(activeIndex, last));

  return (
    <div className="lyrics-container">
      <div className="lyric-line lyric-line--dim">
        {index > 0 ? lines[index - 1].text : "\u00A0"}
      </div>
      <div className="lyric-line lyric-line--active">{lines[index].text}</div>
      <div className="lyric-line lyric-line--dim">
        {index < last ? lines[index + 1].text : "\u00A0"}
      </div>
    </div>
  );
}
