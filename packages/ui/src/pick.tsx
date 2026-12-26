// Picking something out of many: a person, a place, a moment, one of a list.
// What does not fit stays in sight with the reason, so nobody looks for it.

import { CalendarDays, Check, ChevronDown, ChevronLeft, ChevronRight, Search, X } from 'lucide-react';
import { Popover } from 'radix-ui';
import { type KeyboardEvent, type ReactNode, useEffect, useId, useMemo, useRef, useState } from 'react';
import './pick.css';
import { Dialog } from './dialog.tsx';
import { useHost, useWords } from './host.tsx';
import { type Lead, LeadMark } from './marks.tsx';
import { type Shade, tintColor } from './colors.ts';
import type { Tint } from './types.ts';
import { PHONE, useMedia } from './width.ts';
import { readClock } from './words.ts';

/** Opens under its button on a wide window, and as a flyout on a phone. */
function PickButton({ label, empty = label, shown, lead, onClear, not, wide = false, children }: {
  label: string;
  /** What it says while nothing is picked. */
  empty?: string | undefined;
  /** What is picked, or null for nothing yet. */
  shown: ReactNode;
  lead?: Lead | undefined;
  onClear?: (() => void) | undefined;
  not?: string | undefined;
  wide?: boolean;
  children: (close: () => void) => ReactNode;
}) {
  const [open, setOpen] = useState(false);
  const phone = useMedia(PHONE);
  const button = (
    <button type="button" className="nb-pick" disabled={not !== undefined} title={not} data-empty={shown === null || undefined} aria-label={label} aria-haspopup="dialog" aria-expanded={open} onClick={phone ? () => setOpen(true) : undefined}>
      {lead && <LeadMark lead={lead} size={16} />}
      <span>{shown ?? empty}</span>
      <ChevronDown size={15} aria-hidden />
    </button>
  );
  const clear = onClear && shown !== null && !not && <button type="button" className="nb-act nb-pick-clear" data-kind="icon" aria-label={`Clear ${label.toLowerCase()}`} onClick={onClear}><X size={14} /></button>;
  if (phone) {
    return (
      <span className="nb-pick-field" data-clears={clear ? '' : undefined}>
        {button}{clear}
        {open && <Dialog title={label} onClose={() => setOpen(false)}>{children(() => setOpen(false))}</Dialog>}
      </span>
    );
  }
  return (
    <span className="nb-pick-field" data-clears={clear ? '' : undefined}>
      <Popover.Root open={open} onOpenChange={setOpen}>
        <Popover.Trigger asChild>{button}</Popover.Trigger>
        <Popover.Portal>
          <Popover.Content className="nb-pick-panel nb-glass" data-wide={wide || undefined} align="start" sideOffset={5} collisionPadding={12} aria-label={label}>{children(() => setOpen(false))}</Popover.Content>
        </Popover.Portal>
      </Popover.Root>
      {clear}
    </span>
  );
}

export interface Pickable extends Lead {
  id: string;
  name: string;
  note?: string | undefined;
  /** Why it cannot be picked. */
  not?: string | undefined;
  /** The heading it stands under. */
  group?: string | undefined;
}

/** A field to find something in, and the list under it. */
function Finder({ label, options, value, onPick, onDone, none }: { label: string; options: readonly Pickable[] | ((text: string) => readonly Pickable[] | Promise<readonly Pickable[]>); value: readonly string[]; onPick: (one: Pickable) => void; onDone?: (() => void) | undefined; none: string }) {
  const [text, setText] = useState('');
  /** What a search brought, and for which words. */
  const [brought, setBrought] = useState<{ text: string; all: readonly Pickable[] } | null>(null);
  /** Enter came before the answer did. */
  const early = useRef(false);
  const [at, setAt] = useState(0);
  /** Nothing was typed or moved since somebody was picked. */
  const picked = useRef(false);
  const list = useId();
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (typeof options !== 'function') return;
    let old = false;
    const bring = (all: readonly Pickable[]) => {
      if (old) return;
      setBrought({ text, all });
      const [first] = all;
      if (early.current && first && first.not === undefined) onPick(first);
      early.current = false;
    };
    Promise.resolve(options(text)).then(bring, () => bring([]));
    return () => { old = true; };
  }, [text, options]);
  // Found while drawing and not after it, or a quick Enter picks from the list
  // as it was one letter ago.
  const found = useMemo(() => {
    if (typeof options === 'function') return brought?.all ?? null;
    const like = text.trim().toLowerCase();
    return like ? options.filter((one) => one.name.toLowerCase().split(/[\s/]+/).some((_, i, all) => all.slice(i).join(' ').startsWith(like)) || one.name.toLowerCase().includes(like)) : options;
  }, [text, options, brought]);
  const shown = (found ?? []).slice(0, 60);
  const searches = typeof options === 'function' || options.length > 7;
  const go = (step: number) => {
    let to = at;
    do to += step; while (shown[to]?.not !== undefined);
    if (!shown[to]) return;
    setAt(to);
    picked.current = false;
    box.current?.querySelectorAll('[role=option]')[to]?.scrollIntoView({ block: 'nearest' });
  };
  /** The next name starts from an empty field. */
  const take = (one: Pickable) => {
    onPick(one);
    picked.current = true;
    if (text) { setText(''); setAt(0); }
  };
  const keys = (e: KeyboardEvent) => {
    const one = shown[at];
    if (e.key === 'ArrowDown') go(1);
    else if (e.key === 'ArrowUp') go(-1);
    else if (e.key === 'Enter' && at === 0 && typeof options === 'function' && brought?.text !== text) early.current = true;
    // Right after picking somebody, Enter is for what comes next.
    else if (e.key === 'Enter' && picked.current && value.length > 0) onDone?.();
    else if (e.key === 'Enter' && one && one.not === undefined) take(one);
    else return;
    e.preventDefault();
  };
  return (
    <div className="nb-finder" ref={box} onKeyDown={keys} tabIndex={searches ? undefined : 0} data-autofocus={searches ? undefined : ''}>
      {searches && (
        <label className="nb-find" data-first>
          <Search size={16} aria-hidden />
          <input value={text} placeholder={`Find ${label.toLowerCase()}`} aria-label={`Find ${label.toLowerCase()}`} role="combobox" aria-expanded aria-controls={list} aria-activedescendant={shown[at] ? `${list}-${at}` : undefined} spellCheck={false} autoComplete="off" onChange={(e) => { setText(e.target.value); setAt(0); early.current = false; picked.current = false; }} />
        </label>
      )}
      <div className="nb-options" id={list} role="listbox" aria-label={label} data-scroll>
        {shown.map((one, i) => [
          one.group && one.group !== shown[i - 1]?.group && <h3 key={`group-${one.group}`}>{one.group}</h3>,
          <button key={one.id} id={`${list}-${i}`} type="button" role="option" tabIndex={-1} aria-selected={value.includes(one.id)} disabled={one.not !== undefined} data-at={i === at || undefined} onPointerMove={() => i !== at && setAt(i)} onClick={() => take(one)}>
            <LeadMark lead={one} size={16} />
            <span>{one.name}</span>
            {(one.not ?? one.note) && <small>{one.not ?? one.note}</small>}
            {value.includes(one.id) && <Check size={15} aria-hidden />}
          </button>,
        ])}
        {found !== null && shown.length === 0 && <p>{text ? `${none} called "${text}"` : `${none} yet`}</p>}
      </div>
    </div>
  );
}

/** One of a list that is too long to show, with a field to find it. */
export function PickOne({ label, options, value, onPick, clears = false, none = 'Nothing', not }: {
  /** What is picked, in a word or two: `Status`. */
  label: string;
  options: readonly Pickable[];
  value: string | null;
  onPick: (id: string | null) => void;
  /** Nothing is an answer too. */
  clears?: boolean;
  /** Said when nothing is found: `No status`. */
  none?: string;
  not?: string;
}) {
  const now = options.find((one) => one.id === value);
  return (
    <PickButton label={label} shown={now?.name ?? null} lead={now} not={not} onClear={clears ? () => onPick(null) : undefined}>
      {(close) => <Finder label={label} options={options} value={value ? [value] : []} none={none} onPick={(one) => { onPick(one.id); close(); }} />}
    </PickButton>
  );
}

/** Avatars, one or several. */
export function PickPerson({ label, people, value, onPick, several = false, onDone, why, not }: {
  label: string;
  /** The IDs of everyone who could be picked. */
  people: readonly string[];
  value: readonly string[];
  onPick: (ids: string[]) => void;
  several?: boolean;
  /** For a dialog that asks for nothing else: the list is there at once, without
   * a button to open it. Called when Enter is pressed after the last one. */
  onDone?: () => void;
  /** Why someone cannot be picked, such as `Cannot open this`. */
  why?: (id: string) => string | undefined;
  not?: string;
}) {
  const { person, me } = useHost();
  const options = useMemo(() => people.map((id): Pickable => {
    return { id, name: person(id).name, face: id, note: id === me ? 'You' : undefined, not: why?.(id) };
  }).sort((a, b) => Number(a.not !== undefined) - Number(b.not !== undefined)), [people, person, me, why]);
  const names = value.map((id) => person(id).name);
  const [first] = value;
  const finder = (close: () => void) => (
    <Finder
      label={label} options={options} value={value} none="Nobody" onDone={onDone}
      onPick={({ id }) => {
        if (!several) {
          onPick([id]);
          return close();
        }
        onPick(value.includes(id) ? value.filter((one) => one !== id) : [...value, id]);
      }}
    />
  );
  if (onDone) return finder(() => {});
  return (
    <PickButton label={label} shown={names.length > 2 ? `${names[0]} and ${names.length - 1} others` : names.join(' and ') || null} lead={value.length === 1 && first ? { face: first } : undefined} onClear={() => onPick([])} not={not}>
      {finder}
    </PickButton>
  );
}

/** A folder, or anything else in the tree. */
export interface PlaceToPick extends Lead {
  id: string;
  name: string;
  /** Something can be inside it, so it can be entered. */
  holds: boolean;
  /** Why it cannot be picked: `No access`, `Not a folder`. */
  not?: string | undefined;
}

/** Walks through the tree to a place, such as where something moves to. Use it
 * in `show`: `show((close) => <PickPlace title="Move plan.md" … onClose={close} />)` */
export function PickPlace({ title, lead, start, inside, does, onPick, onClose }: {
  title: string;
  lead?: Lead;
  /** The path to begin at, from the organization down. */
  start: readonly PlaceToPick[];
  inside: (id: string) => readonly PlaceToPick[] | Promise<readonly PlaceToPick[]>;
  /** The words on the button: `Move here`. */
  does: string;
  onPick: (place: PlaceToPick) => void;
  onClose: () => void;
}) {
  const [path, setPath] = useState(start);
  const [all, setAll] = useState<readonly PlaceToPick[] | null>(null);
  const here = path.at(-1);
  useEffect(() => {
    if (!here) return;
    let old = false;
    Promise.resolve(inside(here.id)).then((found) => { if (!old) setAll(found.toSorted((a, b) => Number(b.holds && !b.not) - Number(a.holds && !a.not))); }, () => { if (!old) setAll([]); });
    return () => { old = true; };
  }, [here?.id, inside]);
  return (
    <Dialog
      title={title} {...(lead && { lead })} onClose={onClose}
      foot={(
        <>
          <span className="nb-place-why">{here?.not}</span>
          <button type="button" className="nb-act" data-kind="button" onClick={onClose}>Cancel</button>
          <button type="button" className="nb-act" data-kind="button" data-main disabled={!here || here.not !== undefined} onClick={() => { if (here) onPick(here); onClose(); }}>{does}</button>
        </>
      )}
    >
      <nav className="nb-place-path" aria-label="Path">
        {path.map((one, i) => <span key={one.id}><button type="button" aria-current={i === path.length - 1 || undefined} onClick={() => setPath(path.slice(0, i + 1))}>{one.name}</button>{i < path.length - 1 && <i aria-hidden>/</i>}</span>)}
      </nav>
      <div className="nb-options" data-fixed data-scroll>
        {all?.slice(0, 200).map((one) => {
          // It can be entered to look further, even if it cannot be picked.
          const enter = one.holds && one.not !== 'No access' && one.not !== 'Moving this';
          return (
            <button key={one.id} type="button" disabled={!enter} onClick={() => setPath((now) => (now.some((each) => each.id === one.id) ? now : [...now, one]))}>
              <LeadMark lead={one} />
              <span>{one.name}</span>
              {one.not && <small>{one.not}</small>}
              {enter && <ChevronRight size={16} aria-hidden />}
            </button>
          );
        })}
        {all?.length === 0 && <p>Nothing in here yet</p>}
      </div>
    </Dialog>
  );
}

const DAY = 86_400_000;
const WEEKDAYS = ['Mo', 'Tu', 'We', 'Th', 'Fr', 'Sa', 'Su'];

/** A month to pick a day from. The marks show days that have something. */
export function Month({ value, onPick, marks, min, at, band }: {
  /** Any moment in the day that is picked. */
  value: number | null;
  /** Gets the first moment of the day. */
  onPick: (day: number) => void;
  /** The colors of what is on a day. */
  marks?: (day: number) => readonly (Tint | Shade | 'none')[];
  min?: number | undefined;
  /** Beside something that shows days, such as a week: any moment in the month
   * to turn to. It turns again when this changes. Today is solid then, since
   * nothing is picked here. */
  at?: number | undefined;
  /** The first and the last day that are on show there. */
  band?: readonly [number, number] | undefined;
}) {
  const { now } = useHost();
  const words = useWords();
  const today = words.midnight(now());
  const picked = value === null ? null : words.midnight(value);
  // Noon, so a day that is an hour shorter does not end up on the one before.
  const noon = (day: number) => day + DAY / 2;
  const numberOf = (day: number) => Number(words.day(noon(day)).split(' ')[0]);
  const firstOf = (day: number) => words.midnight(noon(day) - (numberOf(day) - 1) * DAY);
  const turned = at === undefined ? null : firstOf(words.midnight(at));
  const [month, setMonth] = useState(() => turned ?? firstOf(picked ?? today));
  useEffect(() => {
    if (turned !== null) setMonth(turned);
  }, [turned]);
  const [from, to] = band ? [words.midnight(band[0]), words.midnight(band[1])] : [1, 0];
  const [focus, setFocus] = useState(picked ?? today);
  const box = useRef<HTMLDivElement>(null);
  const weekday = ['Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat', 'Sun'].indexOf(words.weekday(noon(month)).slice(0, 3));
  const days = Array.from({ length: 42 }, (_, i) => words.midnight(noon(month) + (i - weekday) * DAY));
  const name = (() => {
    const [, short = '', year = ''] = words.day(noon(month)).split(' ');
    return `${short} ${year || new Date(noon(month)).getFullYear()}`;
  })();
  const turn = (by: 1 | -1) => setMonth(firstOf(by === 1 ? words.midnight(noon(month) + 32 * DAY) : words.midnight(noon(month) - 2 * DAY)));
  const goTo = (day: number) => {
    setFocus(day);
    setMonth(firstOf(day));
    requestAnimationFrame(() => box.current?.querySelector<HTMLElement>('[data-day][tabindex="0"]')?.focus());
  };
  return (
    <div className="nb-month" data-beside={at !== undefined || undefined} ref={box}>
      <header>
        <b aria-live="polite">{name}</b>
        <button type="button" className="nb-act" data-kind="icon" aria-label="Month before" onClick={() => turn(-1)}><ChevronLeft size={16} /></button>
        <button type="button" className="nb-act" data-kind="icon" aria-label="Month after" onClick={() => turn(1)}><ChevronRight size={16} /></button>
      </header>
      <div
        className="nb-days" role="grid" aria-label={name}
        onKeyDown={(e) => {
          const step = { ArrowLeft: -1, ArrowRight: 1, ArrowUp: -7, ArrowDown: 7 }[e.key];
          if (!step) return;
          e.preventDefault();
          e.stopPropagation();
          goTo(words.midnight(noon(focus) + step * DAY));
        }}
      >
        {WEEKDAYS.map((one) => <span key={one} aria-hidden>{one}</span>)}
        {days.map((day, i) => {
          const outside = firstOf(day) !== month;
          const has = marks?.(day) ?? [];
          return (
            <button key={day} type="button" data-day aria-label={words.weekday(noon(day))} aria-pressed={day === picked} data-today={day === today || undefined} aria-current={day === today ? 'date' : undefined} data-band={from <= day && day <= to || undefined} data-from={day === from || i % 7 === 0 || undefined} data-to={day === to || i % 7 === 6 || undefined} data-outside={outside || undefined} tabIndex={day === focus || (!days.includes(focus) && day === month) ? 0 : -1} disabled={min !== undefined && day < words.midnight(min)} onClick={() => { setFocus(day); onPick(day); }}>
              {numberOf(day)}
              {has.length > 0 && <i aria-hidden>{has.slice(0, 3).map((tint, i) => <u key={i} style={tint === 'none' ? undefined : { background: tintColor(tint) }} />)}</i>}
            </button>
          );
        })}
      </div>
    </div>
  );
}

/** A day, or a day and a time. */
export function PickTime({ label, empty, value, onPick, clock = false, clears = false, quick = [], min, not }: {
  label: string;
  /** What it says while nothing is picked, such as `Never`. */
  empty?: string | undefined;
  value: number | null;
  onPick: (at: number | null) => void;
  /** Also the time of day. */
  clock?: boolean;
  clears?: boolean;
  /** Answers that need no calendar: `{ name: 'Tomorrow', at }`. */
  quick?: readonly { name: string; at: number }[];
  min?: number;
  not?: string;
}) {
  const words = useWords();
  const { now } = useHost();
  const shown = value === null ? null : clock ? `${words.weekday(value)}, ${words.clock(value)}` : words.weekday(value);
  const time = value === null ? 9 * 60 : Math.round((value - words.midnight(value)) / 60_000);
  const [text, setText] = useState<string | null>(null);
  const typed = text === null ? time : readClock(text);
  const day = value === null ? null : words.midnight(value);
  const set = (to: number, minutes: number) => onPick(clock ? to + minutes * 60_000 : to);
  return (
    <PickButton label={label} empty={empty} shown={shown} lead={{ icon: CalendarDays }} not={not} onClear={clears ? () => onPick(null) : undefined} wide>
      {(close) => (
        <div className="nb-pick-time">
          {quick.length > 0 && <div className="nb-some-of">{quick.map((one) => <button key={one.name} type="button" aria-pressed={value === one.at} onClick={() => { onPick(one.at); close(); }}>{one.name}</button>)}</div>}
          <Month value={value} min={min} onPick={(to) => { set(to, time); if (!clock) close(); }} />
          {clock && (
            <label className="nb-clock">
              <span>Time</span>
              <input
                value={text ?? words.clock((day ?? words.midnight(now())) + time * 60_000)}
                aria-invalid={typed === null} inputMode="text" spellCheck={false}
                onFocus={(e) => e.target.select()}
                onChange={(e) => setText(e.target.value)}
                onKeyDown={(e) => { if (e.key === 'Enter') { e.preventDefault(); e.currentTarget.blur(); close(); } }}
                onBlur={() => { if (typed !== null && text !== null) set(day ?? words.midnight(now()), typed); setText(null); }}
              />
            </label>
          )}
        </div>
      )}
    </PickButton>
  );
}
