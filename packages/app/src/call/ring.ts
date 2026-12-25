// The sound of a call: two soft notes, again and again. Made here, so there is no
// file to load.

const EVERY = 2800;
const NOTES = [[587, 0], [784, 0.22]] as const;

/** Rings until the answer is called. A browser that wants a press first stays
 * silent, and the card on the screen says it as well. */
export function ringing(): () => void {
  let context: AudioContext;
  try {
    context = new AudioContext();
  } catch {
    return () => {};
  }
  const once = () => {
    if (context.state !== 'running') return;
    for (const [pitch, after] of NOTES) {
      const at = context.currentTime + after;
      const note = context.createOscillator();
      const loud = context.createGain();
      note.frequency.value = pitch;
      loud.gain.setValueAtTime(0, at);
      loud.gain.linearRampToValueAtTime(0.12, at + 0.02);
      loud.gain.exponentialRampToValueAtTime(0.0008, at + 0.9);
      note.connect(loud).connect(context.destination);
      note.start(at);
      note.stop(at + 1);
    }
  };
  void context.resume().then(once, () => {});
  const timer = setInterval(once, EVERY);
  return () => {
    clearInterval(timer);
    void context.close().catch(() => {});
  };
}
