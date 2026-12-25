// Choosing a color: its hue and how much of it, and nothing about how light it is.
// That is worked out, so that everything stays readable.

import { type CSSProperties, useEffect, useRef, useState } from 'react';
import './color.css';
import type { Shade } from './colors.ts';
import { hex, onScreen, strongest } from './oklch.ts';

/** Where somebody begins who has no color yet. */
const FIRST: Shade = { hue: 250, saturation: 0 };
/** How much there is of a color at once, if somebody only turns the hue. */
const ENOUGH = 60;
/** How long somebody rests before it counts, with the keys. */
const REST = 400;

const LIGHT = 0.68;
const shown = ({ hue, saturation }: Shade) => hex(onScreen(LIGHT, strongest(LIGHT, hue) * (saturation / 100), hue));
const HUES = `linear-gradient(to right, ${Array.from({ length: 13 }, (_, i) => hex(onScreen(LIGHT, 0.125, i * 30))).join(', ')})`;

/** A hue and its saturation, each on a line. Takes effect at once. */
export function PickColor({ name, note, value, without = null, clears, onTry, onPick, not }: {
  name: string;
  /** What has this color. */
  note?: string | undefined;
  value: Shade | null;
  /** What holds while nothing is chosen. */
  without?: Shade | null;
  /** The words that take the choice back: `Back to the default`. */
  clears: string;
  /** While somebody drags. Null is the end of that. */
  onTry?: ((shade: Shade | null) => void) | undefined;
  onPick: (shade: Shade | null) => void;
  /** Why it cannot be changed. */
  not?: string | undefined;
}) {
  const [draft, setDraft] = useState<Shade | null>(null);
  const now = draft ?? value ?? without ?? FIRST;
  const waiting = useRef<{ shade: Shade; timer: ReturnType<typeof setTimeout> } | null>(null);
  const does = useRef({ onTry, onPick });
  does.current = { onTry, onPick };
  const settle = () => {
    const { current } = waiting;
    if (!current) return;
    clearTimeout(current.timer);
    waiting.current = null;
    does.current.onPick(current.shade);
    does.current.onTry?.(null);
    setDraft(null);
  };
  const last = useRef(settle);
  last.current = settle;
  // Whoever leaves the page in the middle meant what they saw.
  useEffect(() => () => last.current(), []);
  const move = (part: Partial<Shade>) => {
    const next = { ...now, ...part };
    // Turning the hue of nothing would show nothing.
    if (part.hue !== undefined && now.saturation === 0) next.saturation = ENOUGH;
    clearTimeout(waiting.current?.timer);
    waiting.current = { shade: next, timer: setTimeout(() => last.current(), REST) };
    setDraft(next);
    does.current.onTry?.(next);
  };
  const line = (what: 'hue' | 'saturation', most: number, track: string, says: string) => (
    <input
      type="range" min={0} max={most} step={1} value={Math.round(now[what])} disabled={not !== undefined} title={not}
      aria-label={`${name}, ${what}`} aria-valuetext={says} style={{ '--track': track, '--thumb': shown(what === 'hue' ? { hue: now.hue, saturation: Math.max(now.saturation, ENOUGH) } : now) } as CSSProperties}
      onChange={(e) => move({ [what]: Number(e.target.value) })} onPointerUp={settle} onBlur={settle}
    />
  );
  return (
    <div className="nb-color" role="group" aria-label={name}>
      <b><i style={{ '--thumb': shown(now) }} aria-hidden />{name}</b>
      {value && <button type="button" className="nb-act" data-kind="link" disabled={not !== undefined} title={not} onClick={() => { waiting.current = null; setDraft(null); onTry?.(null); onPick(null); }}>{clears}</button>}
      {(not ?? note) && <small>{not ?? note}</small>}
      {line('hue', 360, HUES, `${Math.round(now.hue)} degrees`)}
      {line('saturation', 100, `linear-gradient(to right, ${shown({ ...now, saturation: 0 })}, ${shown({ ...now, saturation: 100 })})`, `${Math.round(now.saturation)} percent`)}
    </div>
  );
}
