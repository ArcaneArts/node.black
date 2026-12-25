// The sound of a call: two soft notes, again and again. Made here, so there is no
// file to load. And whether it may be heard at all.

import type { Day, NoticeSettings } from '@node-black/client';

const EVERY = 2800;
const NOTES = [[587, 0], [784, 0.22]] as const;
const DAYS: readonly Day[] = ['sunday', 'monday', 'tuesday', 'wednesday', 'thursday', 'friday', 'saturday'];

/** The one that was made while somebody pressed something. */
let ready: AudioContext | undefined;

/** Safari lets a page make sounds by itself only with something that was started by
 * a press. So the first press anywhere makes it, and it waits until it rings. */
export function readyToRing(): () => void {
  const first = () => {
    stop();
    if (ready) return;
    try {
      const made = new AudioContext();
      ready = made;
      void made.resume().then(() => made.suspend()).catch(() => {});
    } catch { /* Then the card on the screen has to do. */ }
  };
  const stop = () => {
    removeEventListener('click', first, true);
    removeEventListener('keydown', first, true);
  };
  addEventListener('click', first, true);
  addEventListener('keydown', first, true);
  return stop;
}

/** Rings until the answer is called. A browser that wants a press first stays
 * silent, and the card on the screen says it as well. */
export function ringing(): () => void {
  let context: AudioContext;
  try {
    context = ready ?? new AudioContext();
  } catch {
    return () => {};
  }
  let over = false;
  const once = () => {
    if (over || context.state !== 'running') return;
    // Only phones do, and an iPhone does not let a page.
    navigator.vibrate?.([300, 200, 300]);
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
    over = true;
    clearInterval(timer);
    navigator.vibrate?.(0);
    void (context === ready ? context.suspend() : context.close()).catch(() => {});
  };
}

/** Whether a call may be heard, or only seen. `on` is the conversation and what it
 * is in. */
export function mayRing({ hours, until, nodes }: Pick<NoticeSettings, 'hours' | 'until' | 'nodes'>, on: readonly string[], now: number): boolean {
  if (until !== null && until > now) return false;
  if (nodes.some((one) => one.tell === 'nothing' && on.includes(one.node.ref))) return false;
  const at = new Date(now);
  const minute = at.getHours() * 60 + at.getMinutes();
  const [today, yesterday] = [at.getDay(), (at.getDay() + 6) % 7].map((day) => DAYS[day]);
  const starts = (days: readonly Day[], day: Day | undefined) => day !== undefined && days.includes(day);
  // Hours that end the next morning belong to the evening before.
  return !hours.some(({ days, from, to }) => (from < to
    ? starts(days, today) && minute >= from && minute < to
    : (starts(days, today) && minute >= from) || (starts(days, yesterday) && minute < to)));
}
