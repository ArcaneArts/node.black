// What a program printed, with its colors, and the end of it in sight for as long
// as more comes.

import { ArrowDown } from 'lucide-react';
import { memo, type ReactNode, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { inColors, type Look } from './printed-colors.ts';
import './printed.css';

/** Lines that are drawn together. What is out of sight costs nothing. */
const TOGETHER = 100;
/** How far from the end still counts as being there. */
const NEAR = 40;

const Block = memo(function Block({ text, from }: { text: string; from: string }) {
  const { bits } = useMemo(() => inColors(text, JSON.parse(from) as Look), [text, from]);
  return (
    <div className="nb-printed-lines">
      {bits.map(({ text: some, color, strong, faint }, i) => (color || strong || faint
        ? <span key={i} data-color={color} data-strong={strong || undefined} data-faint={faint || undefined}>{some}</span>
        : some))}
    </div>
  );
});

/** Lines in groups, each with the look it begins with. */
function blocksOf(text: string): { text: string; from: string }[] {
  const out: { text: string; from: string }[] = [];
  let look: Look = {};
  let start = 0;
  let lines = 0;
  const add = (end: number) => {
    const part = text.slice(start, end);
    out.push({ text: part, from: JSON.stringify(look) });
    look = part.includes('\u001b') ? inColors(part, look).look : look;
    start = end;
    lines = 0;
  };
  for (let at = text.indexOf('\n'); at !== -1; at = text.indexOf('\n', at + 1)) {
    lines += 1;
    if (lines === TOGETHER) add(at + 1);
  }
  if (start < text.length) add(text.length);
  return out;
}

export function Printed({ label, text, live = false, before, none = 'Nothing was printed' }: {
  /** What it is from, for someone who cannot see it. */
  label: string;
  /** The text. Colors in it are shown, and nothing else that a terminal would
   * obey may be left in it. */
  text: string;
  /** More is coming. */
  live?: boolean;
  /** What stands above the first line, such as that the beginning is missing. */
  before?: ReactNode;
  /** What to say if there is none. */
  none?: string;
}) {
  const box = useRef<HTMLDivElement>(null);
  const [away, setAway] = useState(false);
  const follows = useRef(true);
  const blocks = useMemo(() => blocksOf(text), [text]);
  const toEnd = () => {
    const it = box.current;
    if (it) it.scrollTop = it.scrollHeight;
  };
  // Before it is painted, or each new line would jump.
  useLayoutEffect(() => {
    if (follows.current) toEnd();
  }, [text]);
  // A window that gets smaller must not push the last line out of sight.
  useEffect(() => {
    const it = box.current;
    if (!it) return;
    const watch = new ResizeObserver(() => follows.current && toEnd());
    watch.observe(it);
    return () => watch.disconnect();
  }, []);
  const moved = () => {
    const it = box.current;
    if (!it) return;
    follows.current = it.scrollHeight - it.scrollTop - it.clientHeight < NEAR;
    setAway(!follows.current);
  };
  return (
    <div className="nb-printed">
      <div ref={box} className="nb-printed-in" role="log" data-live={live || undefined} aria-label={label} aria-live="off" tabIndex={0} onScroll={moved}>
        {before && <div className="nb-printed-before">{before}</div>}
        {blocks.length === 0 ? <p>{live ? 'Nothing printed yet' : none}</p> : blocks.map((one, i) => <Block key={i} {...one} />)}
      </div>
      {away && (
        <button type="button" className="nb-act" onClick={() => { follows.current = true; setAway(false); toEnd(); }}>
          <ArrowDown aria-hidden />{live ? 'Follow' : 'To the end'}
        </button>
      )}
    </div>
  );
}
