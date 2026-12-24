import { ArrowRight, CalendarDays, Check, Plug } from 'lucide-react';
import { type KeyboardEvent, type ReactNode, useRef } from 'react';
import { NOW } from '../../data/time.ts';
import type { Item, Level, Share } from '../../data/types.ts';
import { Faces } from '../../shared/marks.tsx';
import { called, can, command, connects, dated, LEVEL, LEVELS, first, names } from './access.ts';

/** Moves between a few choices with the arrow keys. Moving does not choose,
 * because choosing changes someone's access at once. */
function arrows(e: KeyboardEvent<HTMLElement>, chooses: boolean) {
  const step = { ArrowDown: 1, ArrowRight: 1, ArrowUp: -1, ArrowLeft: -1 }[e.key];
  if (!step) return;
  const all = [...e.currentTarget.querySelectorAll<HTMLElement>('[role=radio]:not(:disabled)')];
  const at = all.findIndex((one) => one === document.activeElement);
  const to = all[(at + step + all.length) % all.length];
  e.preventDefault();
  e.stopPropagation();
  to?.focus();
  if (chooses) to?.click();
}

/** The three levels, each in plain words. One that cannot be chosen stays
 * visible and says why. */
export function Levels({ item, value, not, chooses, onPick }: {
  item: Item;
  value: Level | null;
  /** Why a level cannot be chosen, or null if it can. */
  not?: (level: Level) => string | null;
  /** True while nothing has been shared yet, so the arrow keys may choose. */
  chooses: boolean;
  onPick: (level: Level) => void;
}) {
  const free = LEVELS.filter((one) => !not?.(one));
  return (
    <div className="sh-levels" role="radiogroup" aria-label="What they can do" onKeyDown={(e) => arrows(e, chooses)}>
      {LEVELS.map((level) => {
        const why = not?.(level) ?? null;
        return (
          <button
            key={level}
            type="button"
            role="radio"
            className="sh-level-pick"
            data-level={level}
            aria-checked={value === level}
            disabled={why !== null}
            tabIndex={(value ? value === level : level === free[0]) ? 0 : -1}
            onClick={() => onPick(level)}
          >
            <b>{LEVEL[level]}</b>
            <span>{why ?? can(item, level)}</span>
            {value === level && <Check size={16} aria-hidden />}
          </button>
        );
      })}
    </div>
  );
}

const DAY = 86_400_000;
const UNTIL = [
  { label: 'Never', at: undefined },
  { label: 'Tomorrow', at: NOW + DAY },
  { label: 'In a week', at: NOW + 7 * DAY },
  { label: 'In a month', at: NOW + 30 * DAY },
];

/** Only this folder, and until. Quiet, because most sharing needs neither. */
export function Extras({ item, value, chooses, then, onChange }: {
  item: Item;
  value: Pick<Share, 'onlyThis' | 'until'>;
  chooses: boolean;
  /** What is left once it ends. */
  then: string | null;
  onChange: (value: Pick<Share, 'onlyThis' | 'until'>) => void;
}) {
  const date = useRef<HTMLInputElement>(null);
  const own = value.until !== undefined && !UNTIL.some((one) => one.at === value.until);
  const keep = value.onlyThis ? { onlyThis: true as const } : {};
  const end = (until: number | undefined) => onChange({ ...keep, ...(until ? { until } : {}) });
  return (
    <div className="sh-extras">
      {item.kind === 'folder' && (
        <label className="sh-extra">
          <b>Only this folder</b>
          <small>Folders inside it stay closed</small>
          <input
            type="checkbox"
            role="switch"
            className="switch"
            checked={value.onlyThis ?? false}
            onChange={() => onChange({ ...(value.onlyThis ? {} : { onlyThis: true }), ...(value.until ? { until: value.until } : {}) })}
          />
        </label>
      )}
      <div className="sh-ends">
        <b>Ends</b>
        <div className="sh-chips" role="radiogroup" aria-label="Ends" onKeyDown={(e) => arrows(e, chooses)}>
          {UNTIL.map(({ label, at }) => (
            <button key={label} type="button" role="radio" aria-checked={value.until === at} tabIndex={value.until === at ? 0 : -1} onClick={() => end(at)}>
              {label}
            </button>
          ))}
          <button type="button" role="radio" className="sh-day" aria-checked={own} aria-label="Pick a day" tabIndex={own ? 0 : -1} onClick={() => date.current?.showPicker()}>
            {own && value.until ? dated(value.until) : <><CalendarDays size={18} strokeWidth={1.7} aria-hidden /><span>Pick a day</span></>}
          </button>
          <input
            ref={date}
            type="date"
            tabIndex={-1}
            aria-label="Last day"
            min={new Date(NOW + DAY).toISOString().slice(0, 10)}
            onChange={(e) => e.target.valueAsNumber > NOW && end(e.target.valueAsNumber)}
          />
        </div>
        {value.until && <small>Until {dated(value.until)}{then && `, then ${then}`}</small>}
      </div>
    </div>
  );
}

/** Whoever can connect an AI to an avatar sees what the avatar sees. Some of
 * them may not be able to open this themselves, and that is worth a color. */
export function Connects({ avatar, item, open }: { avatar: string; item: Item; open: ReadonlySet<string> }) {
  const all = connects(avatar);
  const fresh = all.filter((one) => !open.has(one));
  const name = first(avatar);
  return (
    <div className="sh-connects">
      {all.length > 0 ? <Faces ids={all} size={26} /> : <Plug size={18} aria-hidden />}
      <p>
        {all.length > 0 ? <><b>{names(all)}</b> can connect AIs to {name}, and see whatever it sees.</> : <>Nobody can connect an AI to {name} yet.</>}
        {fresh.length > 0 && <span className="sh-alert"> {names(fresh)} cannot open {called(item)} without it.</span>}
      </p>
    </div>
  );
}

export function Command({ item, share }: { item: Item; share: Omit<Share, 'on'> }) {
  return <p className="sh-command" aria-hidden>{command(item, share).map((part) => <span key={part}>{part} </span>)}</p>;
}

/** A line that explains, with what does work instead. */
export function Why({ children, does }: { children: ReactNode; does: { label: string; go?: boolean; run: () => void }[] }) {
  return (
    <div className="sh-why">
      <p>{children}</p>
      {does.length > 0 && (
        <p>
          {does.map(({ label, go, run }) => (
            <button key={label} type="button" className="quiet strong" onClick={run}>{label}{go && <ArrowRight size={14} aria-hidden />}</button>
          ))}
        </p>
      )}
    </div>
  );
}
