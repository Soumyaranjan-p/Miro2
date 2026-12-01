import { useMemo } from "react";

import { useModel } from "../../app/model";
import { EmptyState } from "./EmptyState";

export function LyricsPage() {
  const { snapshot } = useModel();
  const { lyrics, media } = snapshot;

  // Determine the "active" line index based on current playback position.
  // We find the last line whose timestamp is <= current position.
  const activeIndex = useMemo(() => {
    if (!media) return 0;
    let index = 0;
    lyrics.lines.forEach((line, position) => {
      if (line.atMs <= media.positionMs) index = position;
    });
    return index;
  }, [lyrics.lines, media]);

  // --- Status / empty handling ---
  if (lyrics.status === "empty") {
    return (
      <div className="lyrics-container">
        <div className="lyric-line lyric-line--dim">No synced lyrics</div>
        <div className="lyric-line lyric-line--active">No synced lyrics</div>
        <div className="lyric-line lyric-line--dim">No synced lyrics</div>
      </div>
    );
  }

  if (lyrics.status !== "ready" || lyrics.lines.length === 0) {
    return (
      <EmptyState
        title="No lyrics yet"
        hint="Synced lyrics appear once this track has them."
      />
    );
  }

  // --- Build the 3-line karaoke strip ---
  // We always show exactly 3 lines: Previous (dim), Active (bright), Next (dim).
  // The "window" of three lines is determined by activeIndex.
  //   - Line at activeIndex-1 becomes "Previous" (dims, sits at top)
  //   - Line at activeIndex becomes "Active" (bold white, middle)
  //   - Line at activeIndex+1 becomes "Next" (dim, sits at bottom)
  // Clamp indices so we never go out of bounds.

  const clamp = (i: number, min: number, max: number) =>
    i < min ? min : i > max ? max : i;

  const iPrev = clamp(activeIndex - 1, 0, lyrics.lines.length - 1);
  const iAct = clamp(activeIndex, 0, lyrics.lines.length - 1);
  const iNxt = clamp(activeIndex + 1, 0, lyrics.lines.length - 1);

  // When there's only 1 line, it appears in the middle slot dimmed.
  // When there are 2 lines, the first is dimmed (top), second is bold (middle), bottom is dimmed copy.
  const prevLine = lyrics.lines[iPrev];
  const actLine = lyrics.lines[iAct];
  const nxtLine = lyrics.lines[iNxt];

  return (
    <div className="lyrics-container">
      {/* Previous line (top) - always dimmed */}
      <div className="lyric-line lyric-line--dim">{prevLine.text}</div>

      {/* Active line (middle) - bright white */}
      <div className="lyric-line lyric-line--active">{actLine.text}</div>

      {/* Next line (bottom) - always dimmed */}
      <div className="lyric-line lyric-line--dim">{nxtLine.text}</div>
    </div>
  );
}
