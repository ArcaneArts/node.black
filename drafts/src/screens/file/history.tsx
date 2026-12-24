import { RotateCcw, StepBack, StepForward } from 'lucide-react';
import { type ReactNode, useLayoutEffect, useRef, useState } from 'react';
import { user } from '../../data/people.ts';
import { ago, clock, count, day } from '../../data/time.ts';
import { Face } from '../../shared/marks.tsx';
import type { Version } from './data.ts';

const EDGE = 9;
const APART = 78;

/** Every version on one line, oldest first. Drag it, press it or use the arrow
 * keys, and the file above becomes what it was. A taller mark is a bigger
 * change. */
export function History({ versions, at, onAt, onBring, not, offline, end }: {
  versions: Version[];
  at: number;
  onAt: (at: number) => void;
  onBring: () => void;
  /** Why this person cannot bring a version back. */
  not?: string | undefined;
  offline: boolean;
  /** Goes at the end of the first line, on a phone. */
  end?: ReactNode;
}) {
  const last = versions.length - 1;
  const shown = versions[at];
  const past = at < last;
  const rail = useRef<HTMLDivElement>(null);
  const [width, setWidth] = useState(0);
  useLayoutEffect(() => {
    const el = rail.current;
    if (!el) return;
    const look = () => setWidth(el.clientWidth);
    look();
    const size = new ResizeObserver(look);
    size.observe(el);
    return () => size.disconnect();
  }, [last === 0]);

  if (!shown) return null;
  const { name } = user(shown.by);
  const x = (i: number) => EDGE + ((width - 2 * EDGE) * i) / Math.max(1, last);
  const said = (
    <p className="file-said">
      <Face id={shown.by} size={22} />
      <span><b>{name}</b> {shown.did}</span>
      <small>{past ? `${day(shown.at)}, ${clock(shown.at)}` : ago(shown.at)}</small>
    </p>
  );
  if (last === 0) return <div className="file-history"><div className="file-history-top">{said}{end ?? <small className="file-count">The only version</small>}</div></div>;

  return (
    <section className="file-history" aria-label="History" data-past={past || undefined}>
      <div className="file-history-top">
        {said}
        {past && (
          <span className="file-past-does">
            <button type="button" className="button" onClick={() => onAt(last)}>Back to now</button>
            <button type="button" className="button main" disabled={not !== undefined} title={not} onClick={onBring}>
              <RotateCcw size={15} />{not ?? 'Bring this back'}
            </button>
          </span>
        )}
        {end ?? (!past && <small className="file-count">{offline ? 'Older versions need a connection' : count(versions.length, 'version')}</small>)}
      </div>
      <div className="file-rail-row">
        {versions.length > 40 && !offline && (
          <button type="button" className="icon" aria-label="One version earlier" disabled={at === 0} onClick={() => onAt(at - 1)}><StepBack size={16} /></button>
        )}
        <div className="file-rail" ref={rail} data-off={offline || undefined}>
          <input
            type="range"
            min={0}
            max={last}
            step={1}
            value={at}
            disabled={offline}
            aria-label="Version"
            aria-valuetext={past ? `${name} ${shown.did}, ${day(shown.at)}` : 'Now'}
            onChange={(e) => onAt(Number(e.target.value))}
          />
          {width > 0 && <Marks versions={versions} width={width} at={at} x={x} />}
          <i className="file-knob" style={{ left: x(at) }} aria-hidden />
          {width > 0 && <Dates versions={versions} width={width} at={at} x={x} />}
        </div>
        {versions.length > 40 && !offline && (
          <button type="button" className="icon" aria-label="One version later" disabled={!past} onClick={() => onAt(at + 1)}><StepForward size={16} /></button>
        )}
      </div>
    </section>
  );
}

interface Drawn {
  versions: Version[];
  width: number;
  at: number;
  x: (i: number) => number;
}

/** One mark for each version, or for a few together when they do not fit. */
function Marks({ versions, width, at, x }: Drawn) {
  const room = Math.floor((width - 2 * EDGE) / 3);
  const each = Math.max(1, Math.ceil(versions.length / room));
  const marks = [];
  for (let i = 0; i < versions.length; i += each) {
    const some = versions.slice(i, i + each);
    marks.push({ i: Math.min(versions.length - 1, i + (each - 1) / 2), much: Math.max(...some.map((one) => one.much)) });
  }
  const dense = marks.length > 60;
  return (
    <svg className="file-marks" data-dense={dense || undefined} width={width} height={30} aria-hidden>
      {!dense && <line x1={EDGE} x2={width - EDGE} y1={15} y2={15} />}
      {!dense && <line className="on" x1={EDGE} x2={x(at)} y1={15} y2={15} />}
      {marks.map(({ i, much }) => {
        const height = dense ? 4 + much * 20 : 8 + much * 14;
        const w = dense ? 1.5 : 3;
        return <rect key={i} className={i <= at ? 'on' : undefined} x={x(i) - w / 2} y={15 - height / 2} width={w} height={height} rx={w / 2} />;
      })}
    </svg>
  );
}

const MONTHS = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'];

/** Dates under the marks, as many as fit. */
function Dates({ versions, width, at, x }: Drawn) {
  const long = versions.length > 24;
  const month = (when: number) => {
    const date = new Date(when);
    return `${MONTHS[date.getUTCMonth()] ?? ''} ${date.getUTCFullYear()}`;
  };
  const name = (when: number) => (long ? month(when) : day(when));
  const out: { i: number; text: string }[] = [];
  versions.slice(0, -1).forEach((one, i) => {
    const text = name(one.at);
    const before = out.at(-1);
    if (before && (before.text === text || x(i) - x(before.i) < (before.i === 0 ? APART * 1.4 : APART))) return;
    if (width - x(i) < APART) return;
    out.push({ i, text });
  });
  return (
    <div className="file-dates" aria-hidden>
      {out.map(({ i, text }) => <span key={i} style={{ left: x(i) }} data-first={i === 0 || undefined} data-on={i === at || undefined}>{text}</span>)}
      <span data-last data-on={at === versions.length - 1 || undefined}>Now</span>
    </div>
  );
}
