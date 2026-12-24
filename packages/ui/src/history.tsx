import { RotateCcw, StepBack, StepForward } from 'lucide-react';
import { type ReactNode, useRef } from 'react';
import './history.css';
import { useHost, useWords } from './host.tsx';
import { useWidthOf } from './lines.ts';
import { FaceAt } from './marks.tsx';
import { count } from './words.ts';

export interface Version {
  id: string;
  who: string;
  at: number;
  /** After their name: `replaced the picture`. */
  did: string;
  /** How much of it changed, from 0 to 1. A taller mark. */
  much: number;
}

const EDGE = 9;
const APART = 78;

/** Every version on one line, oldest first. Drag it, press it or use the arrow
 * keys, and what is above becomes what it was. Goes in the `foot` of a
 * `Screen`. */
export function History({ versions, at, onAt, onBring, not, offline = false, end }: {
  versions: readonly Version[];
  /** Which one is shown. The last is now. */
  at: number;
  onAt: (at: number) => void;
  /** Makes the shown one the newest. */
  onBring: () => void;
  /** Why this person cannot, such as `Needs Write`. */
  not?: string | undefined;
  offline?: boolean;
  /** At the end of the first line, instead of how many there are. */
  end?: ReactNode;
}) {
  const { person } = useHost();
  const { ago, moment, day } = useWords();
  const last = versions.length - 1;
  const shown = versions[at];
  const past = at < last;
  const rail = useRef<HTMLDivElement>(null);
  const width = useWidthOf(rail, last === 0);
  if (!shown) return null;
  const { name } = person(shown.who);
  const x = (i: number) => EDGE + ((width - 2 * EDGE) * i) / Math.max(1, last);
  const many = versions.length > 40 && !offline;
  const said = (
    <p className="nb-history-said">
      <FaceAt who={shown.who} px={22} />
      <span><b>{name}</b> {shown.did}</span>
      <small>{past ? moment(shown.at) : ago(shown.at)}</small>
    </p>
  );
  if (last === 0) return <div className="nb-history"><div className="nb-history-top">{said}{end ?? <small className="nb-history-count">The only version</small>}</div></div>;

  return (
    <section className="nb-history" aria-label="History" data-past={past || undefined}>
      <div className="nb-history-top">
        {said}
        {past && (
          <span className="nb-history-does">
            <button type="button" className="nb-act" data-kind="button" onClick={() => onAt(last)}>Back to now</button>
            <button type="button" className="nb-act" data-kind="button" data-main disabled={not !== undefined} title={not} onClick={onBring}><RotateCcw size={15} aria-hidden /><span>{not ?? 'Bring this back'}</span></button>
          </span>
        )}
        {end ?? (!past && <small className="nb-history-count">{offline ? 'Older versions need a connection' : count(versions.length, 'version')}</small>)}
      </div>
      <div className="nb-rail-row">
        {many && <button type="button" className="nb-act" data-kind="icon" aria-label="One version earlier" disabled={at === 0} onClick={() => onAt(at - 1)}><StepBack size={16} /></button>}
        <div className="nb-rail" ref={rail} data-off={offline || undefined}>
          <input
            type="range" min={0} max={last} step={1} value={at} disabled={offline}
            aria-label="Version" aria-valuetext={past ? `${name} ${shown.did}, ${day(shown.at)}` : 'Now'}
            onChange={(e) => onAt(Number(e.target.value))}
          />
          {width > 0 && <Marks versions={versions} width={width} at={at} x={x} />}
          <i className="nb-knob" style={{ left: x(at) }} aria-hidden />
          {width > 0 && <Dates versions={versions} width={width} at={at} x={x} />}
        </div>
        {many && <button type="button" className="nb-act" data-kind="icon" aria-label="One version later" disabled={!past} onClick={() => onAt(at + 1)}><StepForward size={16} /></button>}
      </div>
    </section>
  );
}

interface Drawn {
  versions: readonly Version[];
  width: number;
  at: number;
  x: (i: number) => number;
}

/** One mark for each version, or for a few together when they do not fit. */
function Marks({ versions, width, at, x }: Drawn) {
  const room = Math.max(1, Math.floor((width - 2 * EDGE) / 3));
  const each = Math.max(1, Math.ceil(versions.length / room));
  const marks: { i: number; much: number }[] = [];
  for (let i = 0; i < versions.length; i += each) {
    marks.push({ i: Math.min(versions.length - 1, i + (each - 1) / 2), much: Math.max(...versions.slice(i, i + each).map((one) => one.much)) });
  }
  const dense = marks.length > 60;
  return (
    <svg className="nb-marks" width={width} height={30} aria-hidden>
      {!dense && <line x1={EDGE} x2={width - EDGE} y1={15} y2={15} />}
      {!dense && <line data-on x1={EDGE} x2={x(at)} y1={15} y2={15} />}
      {marks.map(({ i, much }) => {
        const height = dense ? 4 + much * 20 : 8 + much * 14;
        const w = dense ? 1.5 : 3;
        return <rect key={i} data-on={i <= at || undefined} x={x(i) - w / 2} y={15 - height / 2} width={w} height={height} rx={w / 2} />;
      })}
    </svg>
  );
}

/** Dates under the marks, as many as fit. */
function Dates({ versions, width, at, x }: Drawn) {
  const { day } = useWords();
  const out: { i: number; text: string }[] = [];
  const long = versions.length > 24;
  versions.slice(0, -1).forEach((one, i) => {
    const text = long ? day(one.at).replace(/^\d+ /, '') : day(one.at);
    const before = out.at(-1);
    if (before && (before.text === text || x(i) - x(before.i) < (before.i === 0 ? APART * 1.4 : APART))) return;
    if (width - x(i) < APART) return;
    out.push({ i, text });
  });
  return (
    <div className="nb-dates" aria-hidden>
      {out.map(({ i, text }) => <span key={i} style={{ left: x(i) }} data-first={i === 0 || undefined} data-on={i === at || undefined}>{text}</span>)}
      <span data-last data-on={at === versions.length - 1 || undefined}>Now</span>
    </div>
  );
}
