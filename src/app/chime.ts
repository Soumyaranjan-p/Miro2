/**
 * The deep-work chime: two soft tones, no asset, no player. Created on
 * demand — a suspended AudioContext only resumes on a user gesture chain,
 * which the click that started the session provides. Reduced nothing here:
 * a sound is the point, the Settings switch is the off.
 */
export function chime(kindWork: boolean): void {
  try {
    const Ctx =
      window.AudioContext ??
      (window as unknown as { webkitAudioContext?: typeof AudioContext })
        .webkitAudioContext;
    if (!Ctx) return;
    const ctx = new Ctx();
    const now = ctx.currentTime;

    // A finished work round answers up (E5); a finished break asks back
    // down (A4). Two notes, quiet, with a long tail.
    const base = kindWork ? 659.25 : 440.0;
    const notes = [
      { at: 0.0, freq: base, dur: 0.35 },
      { at: 0.22, freq: base * 1.335, dur: 0.6 },
    ];

    for (const note of notes) {
      const osc = ctx.createOscillator();
      const gain = ctx.createGain();
      osc.type = "sine";
      osc.frequency.setValueAtTime(note.freq, now + note.at);
      gain.gain.setValueAtTime(0.0001, now + note.at);
      gain.gain.exponentialRampToValueAtTime(0.16, now + note.at + 0.03);
      gain.gain.exponentialRampToValueAtTime(0.0001, now + note.at + note.dur);
      osc.connect(gain).connect(ctx.destination);
      osc.start(now + note.at);
      osc.stop(now + note.at + note.dur + 0.05);
    }

    window.setTimeout(() => void ctx.close().catch(() => undefined), 1_200);
  } catch {
    // Audio unavailable (webview policy, no device): the notification the
    // Rust thread fired still carries the news.
  }
}
