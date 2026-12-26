// Every calendar somebody can open, over each other. The address says which
// view and which day: `week/2026-12-24`.

import { type AppScreen, chooseIn, go, replace, toApp, toRef, useBeingAt, useLinks, useOfflineStrip, useRoute, useSetup, withQuery } from '@node-black/app';
import { type Entry, nodeOf, partOf, refOf, refToRecord, useAsk, useClient, useList } from '@node-black/client';
import { Act, ActMenu, ActRow, acts, Browse, Canvas, closeMenu, Dialog, Form, Loading, Month, Nothing, OneOf, openMenu, PickOne, say, Screen, Section, show, SomeOf, type Thing, type Values, useClock, useWidth, useWords } from '@node-black/ui';
import { CalendarCheck, CalendarDays, CalendarPlus, CalendarSearch, ChevronDown, ChevronLeft, ChevronRight, Copy, FolderSearch, Globe, Layers, Pencil, Plus, Smartphone, Sparkles, Trash2 } from 'lucide-react';
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { useAnswers } from './answers.ts';
import { setAway } from './away.ts';
import { inOrder } from './beside.ts';
import { add, answer, move, remove, whichOf } from './change.ts';
import { useEvents } from './data.ts';
import { addMonths, DAY, type DayNumber, fromDate, monthOf, partsOf, toDate, weekday, weekOf, zoneClock } from './days.ts';
import { Elsewhere } from './elsewhere.tsx';
import { EventPanel, middle } from './event-panel.tsx';
import { daysOf, type Placed } from './events.ts';
import { findTime } from './find-time.tsx';
import { eventFields, REMINDERS, timesToValues, toFields } from './form.ts';
import { timeOf } from './grid/block.tsx';
import type { Times } from './grid/drag.ts';
import { Hours } from './grid/hours.tsx';
import { MIDDLE, Weeks, Year } from './grid/month.tsx';
import { Strip as WeekStrip } from './grid/strip.tsx';
import { useWaiting } from './letters.tsx';
import { quickAdd } from './quick.tsx';
import type { AnswerTo } from './types.ts';
import { setBeside, useBeside, zones as allZones } from './zone.ts';

const VIEWS = { day: 'Day', three: '3 days', week: 'Week', month: 'Month', agenda: 'Agenda', year: 'Year' } as const;
type View = keyof typeof VIEWS;
const isView = (text: string | undefined): text is View => text !== undefined && Object.hasOwn(VIEWS, text);
const COUNT = { day: 1, three: 3, week: 7 } as const;
const HOURS = (view: View): view is keyof typeof COUNT => view in COUNT;
/** The folder a calendar is in, with the calendar chosen there. */
function showInTree(calendar: Entry): void {
  const folder = calendar.above.at(-1);
  if (!folder) return go('/shared');
  chooseIn(folder.ref, calendar.ref);
  go(toRef(folder.ref));
}
/** A view at a day, of every calendar together or of `one` alone. */
const toView = (view: View, day: DayNumber, one?: string): string => `${toApp('calendar', `${view}/${toDate(day)}`)}${one === undefined ? '' : `?open=${encodeURIComponent(one)}`}`;
/** An address that opens one event on its day, and a comment on it. */
const toEvent = (view: View, day: DayNumber, ref: string, comment?: string | null): string => `${toApp('calendar', `${view}/${toDate(day)}`)}?open=${encodeURIComponent(ref)}${comment ? `&comment=${encodeURIComponent(comment)}` : ''}`;
/** Where a view starts, so that a day is in it. */
const begin = (view: View, day: DayNumber): DayNumber => (view === 'week' ? weekOf(day) : view === 'month' ? monthOf(day) : day);

/** The time, twice a minute. */
function useNow(clock: () => number): number {
  const [now, setNow] = useState(clock);
  useEffect(() => {
    const every = setInterval(() => setNow(clock()), 30_000);
    return () => clearInterval(every);
  }, [clock]);
  return now;
}

export default function Calendar({ at, open }: AppScreen) {
  const client = useClient();
  const links = useLinks();
  const { me } = client;
  const { items: users } = useList('avatars', {});
  const others = useMemo(() => users.filter((it) => it.id !== me).map((it) => it.id), [users, me]);
  const phone = useWidth() === 'phone';
  // An app of its own on a phone has searching, the bell and the account in the
  // same bar. So the calendars move to the menu, and this year goes without saying.
  const { only } = useSetup();
  const alone = phone && only !== undefined;
  // Beside the small month, the bar has no room for four views in a row.
  const roomy = useWidth(220) === 'desktop';
  const { now: read, timeZone, hour12 } = useClock();
  const strip = useOfflineStrip();
  const zone = useMemo(() => zoneClock(timeZone), [timeZone]);
  const beside = useBeside();
  const clocks = useMemo(() => (beside && beside !== zone.name ? [zone, zoneClock(beside)] : [zone]), [zone, beside]);
  const now = zone.toClock(useNow(read));
  const today = Math.floor(now / DAY);

  const [name, date] = at.split('/');
  const view: View = isView(name) ? name : phone ? 'day' : 'week';
  const asked = date && /^\d{4}-\d{2}-\d{2}$/.test(date) ? fromDate(date) : today;
  // Scrolling a month writes the Monday it stopped at. Any other day means its
  // month.
  const day: DayNumber = !date ? begin(view, today) : view === 'month' && weekday(asked) !== 0 ? monthOf(asked) : asked;
  // One calendar alone. A phone has all of them in one, and nothing that leads back
  // from one to the others.
  const just = !phone && open !== undefined && partOf(open).kind === 'node' ? refOf(nodeOf(open)) : undefined;
  const to = useCallback((next: View, on: DayNumber) => toView(next, on, just), [just]);
  // Scrolling is not going somewhere, so it leaves no steps for Back.
  const onDay = useCallback((on: DayNumber) => replace(to(view, on)), [to, view]);
  /** Where it is going. The page follows a moment later, and a second press
   * counts from here. */
  const aim = useRef(day);
  useEffect(() => {
    aim.current = day;
  }, [day]);
  const show_ = useCallback((next: View, on: DayNumber) => {
    aim.current = on;
    go(to(next, on));
  }, [to]);

  /** Which day another view is about: today if it is in sight. A month and a
   * year lead back to where somebody was. */
  const was = useRef(day);
  const aboutDay = useCallback((): DayNumber => {
    const { year } = partsOf(day);
    const month = monthOf(view === 'month' ? weekOf(day) + MIDDLE : day);
    const [first, last] = view === 'year' ? [Date.UTC(year, 0, 1) / DAY, Date.UTC(year, 11, 31) / DAY]
      : view === 'month' ? [month, addMonths(month, 1) - 1]
        : [day, HOURS(view) ? day + COUNT[view] - 1 : day];
    const wide = view === 'month' || view === 'year';
    return (wide ? [was.current, today] : [today]).find((one) => one >= first && one <= last) ?? first;
  }, [view, day, today]);
  useEffect(() => {
    if (view !== 'month' && view !== 'year') was.current = aboutDay();
  }, [view, aboutDay]);

  // A little more than what is in sight, so scrolling finds it there.
  const [from, until] = useMemo((): [DayNumber, DayNumber] => {
    if (view === 'year') return [Date.UTC(partsOf(day).year, 0, 1) / DAY, Date.UTC(partsOf(day).year, 11, 31) / DAY];
    if (view === 'agenda') return [day, day + 90];
    const month = monthOf(day);
    return [view === 'month' || phone ? addMonths(month, -1) : monthOf(day - 14), view === 'month' || phone ? addMonths(month, 3) - 1 : day + 21];
  }, [view, day, phone]);
  const { events, calendars, loading } = useEvents(from, until, zone, just);

  const single = calendars.find((it) => it.node.ref === just);

  const [chosen, setChosen] = useState<string | null>(null);
  const [draft, setDraft] = useState<Times | null>(null);
  const [side, setSide] = useState(false);
  const one = useMemo(() => events.find((it) => it.uid === chosen) ?? null, [events, chosen]);
  // All of them are in sight at once. Somebody is at the one they came for, or whose
  // event they opened.
  useBeingAt(one?.calendar.ref ?? open ?? null);
  const writable = useMemo(() => calendars.filter((it) => it.writes), [calendars]);
  const into = writable.find((it) => it.node.ref === open) ?? writable.find((it) => it.node.above.some((folder) => folder.ref === `node:${me}`)) ?? writable[0];
  const drawn = useMemo((): readonly Placed[] => (draft && into ? [...events, {
    uid: 'draft', title: 'New event', ...draft, tint: into.tint, light: false, calendar: into.node, moves: true, seen: { id: '', title: '', start: 0, end: 0, busy: true },
  }] : events), [events, draft, into]);

  const close = useCallback(() => {
    setChosen(null);
    setDraft(null);
    setSide(false);
  }, []);
  const onOpen = useCallback((it: Placed | null) => {
    if (!it) return close();
    if (it.uid === 'draft') return;
    setDraft(null);
    setChosen(it.uid);
    setSide(true);
  }, [close]);
  // Somebody came for one event, from a notice, a link or a search. A series
  // opens at its next time.
  const sought = useMemo(() => {
    const part = open === undefined ? undefined : partOf(open);
    return open !== undefined && part?.kind === 'record' && part.type === 'event' ? { ref: refOf(nodeOf(open)), id: part.id } : null;
  }, [open]);
  const { data: found, error: gone } = useAsk('call', useMemo(() => (sought && !date ? { ref: sought.ref, action: 'open', on: sought.id, input: { zone: zone.name } } : null), [sought, date, zone]));
  const came = useRef<string>(undefined);
  useEffect(() => {
    if (!sought || !open || came.current === open || loading) return;
    const after = date ? day * DAY : now;
    const next = events.filter((it) => it.calendar.ref === sought.ref && it.seen.id === sought.id && it.to > after).sort((a, b) => a.from - b.from)[0];
    const start = (found?.reply as AnswerTo['open'] | undefined)?.start;
    if (next && date) {
      came.current = open;
      onOpen(next);
    } else if (next || start !== undefined) {
      const on = next ? daysOf(next)[0] : typeof start === 'string' ? fromDate(start) : Math.floor(zone.toClock(start ?? 0) / DAY);
      replace(toEvent(view, begin(view, on), open, new URLSearchParams(location.search).get('comment')));
    } else if (gone) {
      came.current = open;
      say('That event is not there any more');
    }
  }, [sought, open, loading, date, day, now, events, found, gone, zone, view, onOpen]);
  const onMake = useCallback((times: Times) => {
    if (!into) return;
    setChosen('draft');
    setDraft(times);
    setSide(true);
  }, [into]);
  const onMove = useCallback((it: Placed, times: Times) => {
    if (it.uid === 'draft') return setDraft(times);
    whichOf(it, middle(), (which) => move(client, it, times, which, zone));
  }, [client, zone]);
  const fresh = useCallback(() => {
    if (into) phone ? quickAdd(into, zone, hour12) : onMake(nextHour(now, day, view));
  }, [into, phone, zone, hour12, onMake, now, day, view]);
  // `?new` opens the form at once, such as from the icon of the app on a phone.
  const { query } = useRoute();
  const wants = query.has('new');
  useEffect(() => {
    if (!wants || loading) return;
    replace(withQuery(query, { new: null }));
    if (into) fresh();
    else say('There is no calendar you can add to yet');
  }, [wants, loading, query, into, fresh]);
  const find = useCallback((it: Placed | null) => findTime({
    calendars, day: Math.max(today, it ? daysOf(it)[0] : day), minutes: it && !it.days ? (it.to - it.from) / 60_000 : 60, zone, hour12,
    onPick: (times) => (it ? onMove(it, times) : onMake(times)),
  }), [calendars, today, day, zone, hour12, onMove, onMake]);

  const event = useMemo(() => {
    const no = (it: Placed) => (it.moves ? undefined : it.light ? 'Change it where it lives' : 'Needs Write');
    return acts<Placed>()('event', {
      edit: { label: 'Open', icon: Pencil, keys: 'Enter', does: onOpen },
      yes: { label: 'Yes, I come', fits: (it) => it.seen.invited === true, does: (it) => whichOf(it, middle(), (which) => answer(client, it, 'yes', which)) },
      no: { label: 'No, I do not', fits: (it) => it.seen.invited === true, does: (it) => whichOf(it, middle(), (which) => answer(client, it, 'no', which)) },
      copy: { label: 'Copy link', icon: Copy, does: (it) => links.copy(it.home ? toRef(it.home) : toEvent('week', begin('week', daysOf(it)[0]), refToRecord(it.calendar.ref, 'event', it.seen.id))) },
      tree: { label: 'Show in tree', icon: FolderSearch, does: (it) => showInTree(it.calendar) },
      remove: { label: 'Remove', icon: Trash2, keys: 'Backspace', not: no, does: (it) => whichOf(it, middle(), (which) => { remove(client, it, which); close(); }) },
    });
  }, [client, onOpen, close]);
  const menu = useMemo(() => [event.edit, event.yes, event.no, '-' as const, event.copy, event.tree, '-' as const, event.remove], [event]);
  const onMenu = useCallback((it: Placed, spot: { x: number; y: number }) => {
    if (it.uid !== 'draft') openMenu({ at: spot, about: it.title, acts: menu, on: it });
  }, [menu]);
  const onRemove = useCallback((it: Placed) => {
    if (it.uid === 'draft') return close();
    const why = event.remove.not?.(it);
    if (why) say(why);
    else event.remove.does(it);
  }, [event, close]);

  /** Not the dates of tables and such, which another app cannot open. */
  const own = useMemo(() => calendars.filter((it) => !it.other).map((it) => ({ ref: it.node.ref, name: it.node.name })), [calendars]);
  const changeable = useMemo(() => writable.map((it) => it.node), [writable]);
  const waiting = useWaiting(changeable);
  useAnswers(changeable);

  const step = useCallback((by: -1 | 1) => {
    const day = aim.current;
    if (HOURS(view)) return show_(view, day + by * COUNT[view]);
    if (view === 'year') return show_(view, addMonths(day, by * 12));
    return show_(view, addMonths(monthOf(view === 'month' ? weekOf(day) + MIDDLE : day), by));
  }, [view, show_]);
  const screen = useMemo(() => acts()('calendar', {
    today: { label: 'Today', keys: 'T', does: () => show_(view, begin(view, today)) },
    before: { label: 'Before', icon: ChevronLeft, keys: 'ArrowLeft', does: () => step(-1) },
    after: { label: 'After', icon: ChevronRight, keys: 'ArrowRight', does: () => step(1) },
    ...Object.fromEntries(Object.entries(VIEWS).map(([id, label], i) => [id, { label, keys: String(i + 1), on: () => view === id, alone: true, does: () => show_(id as View, begin(id as View, aboutDay())) }])) as unknown as Record<View, { label: string; does: () => void }>,
    quick: { label: 'Add from a sentence', icon: Sparkles, keys: 'Q', not: () => (into ? undefined : 'No calendar you can change'), does: () => into && quickAdd(into, zone, hour12) },
    find: { label: 'Find a time', icon: CalendarSearch, keys: 'F', does: () => find(null) },
    fresh: { label: 'New calendar', icon: CalendarPlus, does: () => show((shut) => <NewCalendar onClose={shut} />) },
    elsewhere: { label: 'Use in another app', icon: Smartphone, not: () => (own.length > 0 ? undefined : 'There is no calendar yet'), does: () => show((shut) => <Elsewhere calendars={own} onClose={shut} />) },
    which: { label: 'Calendars', icon: Layers, fits: () => alone, does: () => { setChosen(null); setDraft(null); setSide(true); } },
    zone: { label: 'Another time zone', icon: Globe, does: () => show((shut) => <Zones onClose={shut} />) },
  }), [view, today, into, own, zone, hour12, step, show_, find, aboutDay, alone]);
  const all = [screen.today, screen.before, screen.after, '-' as const, ...(Object.keys(VIEWS) as View[]).map((id) => screen[id]), '-' as const, screen.which, screen.quick, screen.find, screen.fresh, screen.elsewhere, screen.zone];

  const { month, year } = partsOf(view === 'month' ? weekOf(day) + MIDDLE : HOURS(view) ? day + Math.floor(COUNT[view] / 2) : day);
  // What is on show, in the small month beside it. A month or a year would fill
  // all of it.
  const last = HOURS(view) ? day + COUNT[view] - 1 : view === 'agenda' ? day + 89 : null;
  const band = last === null ? undefined : [zone.toMoment(day * DAY), zone.toMoment(last * DAY)] as const;
  const title = view === 'year' ? String(year) : alone && year === partsOf(today).year ? new Date(Date.UTC(year, month - 1, 1)).toLocaleDateString('en-GB', { month: 'long', timeZone: 'UTC' }) : `${new Date(Date.UTC(year, month - 1, 1)).toLocaleDateString('en-GB', { month: roomy || phone ? 'long' : 'short', timeZone: 'UTC' })} ${year}`;
  const grid = { events: drawn, waits: loading, day, now, hour12, chosen, makes: into !== undefined, onDay, onOpen, onMake, onMove, onMenu, onRemove, onGo: (on: DayNumber) => show_('day', on) };

  const marks = useMemo(() => {
    const byDay = new Map<DayNumber, Placed['tint'][]>();
    for (const it of events) {
      const there = byDay.get(daysOf(it)[0]) ?? [];
      if (!there.includes(it.tint)) byDay.set(daysOf(it)[0], [...there, it.tint]);
    }
    return byDay;
  }, [events]);
  const list = (
    <>
      <Month value={null} at={zone.toMoment(Date.UTC(year, month - 1, 15))} band={band} onPick={(moment) => show_(view, begin(view, Math.floor(zone.toClock(moment) / DAY)))} marks={(moment) => marks.get(Math.floor(zone.toClock(moment) / DAY)) ?? []} />
      {single ? <Section title={single.node.name} quiet><ActRow><Act do={{ label: 'All calendars', icon: Layers, does: () => go(toView(view, day)) }} /></ActRow></Section> : calendars.length > 0 && <Section title="Calendars" quiet>
        <SomeOf
          label="Calendars" value={calendars.filter((it) => !it.hidden).map((it) => it.node.ref)} options={inOrder(calendars).map((it) => ({ id: it.node.ref, name: it.node.name, tint: it.tint }))}
          onPick={(on) => {
            for (const it of calendars) {
              if (on.includes(it.node.ref) !== it.hidden) continue;
              if (it.other) {
                setAway(it.node.ref, !it.hidden);
                continue;
              }
              client.do('call', { ref: it.node.ref, action: 'look_like', input: { hidden: !it.hidden } }, {
                waits: true,
                guess: (op, input, was) => (op === 'call' && 'action' in input && input.action === 'look' && input.ref === it.node.ref ? { ...was, reply: { ...(was as { reply: object }).reply, hidden: !it.hidden } } : was),
              });
            }
          }}
        />
      </Section>}
    </>
  );
  const panel = draft && into ? { name: 'New event', children: <New key={`${draft.days}`} times={draft} into={into.node.ref} calendars={inOrder(writable).map((it) => ({ ref: it.node.ref, name: it.node.name }))} zone={zone} people={others} onTimes={setDraft} onClose={close} /> }
    : one ? { name: 'Event', children: <EventPanel key={one.uid} one={one} zone={zone} hour12={hour12} onClose={close} onFindTime={() => find(one)} /> }
      : { name: 'Calendars', children: list };

  const lists = view === 'agenda' || phone && view === 'day';
  const body = () => {
    if (calendars.length === 0) {
      if (loading) return <Loading />;
      return <Nothing title="No calendars yet" icon={CalendarDays} act={screen.fresh}>Make one, or ask somebody to share theirs.</Nothing>;
    }
    if (lists) return <Agenda events={drawn} waits={loading} from={day} days={view === 'agenda' ? 90 : 1} hour12={hour12} menu={menu} onOpen={onOpen} {...(phone && view === 'day' && { above: <Canvas reason="A week of days that folds out into its month" label="Days"><WeekStrip day={day} today={today} marks={marks} onPick={(on) => show_('day', on)} month={(shut) => <Month value={zone.toMoment(day * DAY)} onPick={(moment) => { shut(); show_('day', Math.floor(zone.toClock(moment) / DAY)); }} marks={(moment) => marks.get(Math.floor(zone.toClock(moment) / DAY)) ?? []} />} /></Canvas> })} />;
    if (view === 'year') return <Canvas tall reason="Twelve months with how full each day is" label={title}><Year events={events} day={day} now={now} onGo={(on) => show_('day', on)} onMonth={(on) => show_('month', on)} /></Canvas>;
    if (HOURS(view)) return <Canvas tall reason="A grid of time where events are drawn, moved and stretched" label={title}><Hours {...grid} count={COUNT[view]} zones={clocks} /></Canvas>;
    return <Canvas tall reason="A grid of time where events are drawn, moved and stretched" label={title}><Weeks {...grid} /></Canvas>;
  };
  return (
    <Screen
      title={title} room={lists ? 'normal' : 'full'} acts={all} {...(lists && view === 'day' && { aside: { before: () => step(-1), after: () => step(1) } })}
      strip={strip ?? waiting}
      tools={phone ? <Act quiet do={{ ...screen.today, icon: CalendarCheck }} /> : <><Act quiet do={screen.before} />{roomy ? <Act do={screen.today} /> : <Act quiet do={{ ...screen.today, icon: CalendarCheck }} />}<Act quiet do={screen.after} />{roomy
        ? <OneOf<View> label="View" value={view} onPick={(next) => show_(next, begin(next, aboutDay()))} options={(['day', 'week', 'month', 'agenda'] as const).map((id) => ({ id, name: VIEWS[id] }))} />
        : <ActMenu label={VIEWS[view]} icon={ChevronDown} about="View" acts={(Object.keys(VIEWS) as View[]).map((id) => screen[id])} on={undefined} />}</>}
      main={into && <Act main do={{ label: 'New event', icon: Plus, keys: 'C', does: fresh }} />}
      panel={{ ...panel, icon: Layers, ...(alone && { narrow: 'menu' as const }), ...((phone || draft || one) && { open: side, onOpen: (on: boolean) => (on ? setSide(true) : close()) }) }}
    >
      {body()}
    </Screen>
  );
}

/** Where a new event begins if nobody pointed at a time. */
function nextHour(now: number, day: DayNumber, view: View): Times {
  const today = Math.floor(now / DAY);
  const there = HOURS(view) && today >= day && today < day + COUNT[view] || view === 'month' ? Math.ceil(now / 3_600_000) * 3_600_000 : day * DAY + 9 * 3_600_000;
  return { from: there, to: there + 3_600_000, days: false };
}


function New({ times, into, calendars, zone, people, onTimes, onClose }: {
  times: Times;
  into: string;
  calendars: readonly { ref: string; name: string }[];
  zone: ReturnType<typeof zoneClock>;
  people: readonly string[];
  onTimes: (times: Times) => void;
  onClose: () => void;
}) {
  const client = useClient();
  const start: Values = { title: '', ...timesToValues(times, zone), repeats: 'never', calendar: into, busy: !times.days, private: false, reminder: 'usual' };
  return (
    <Form
      key={`${times.from}/${times.to}`} starts does="Add" start={start} fields={eventFields(times, { calendars, people, fresh: true })} onCancel={onClose}
      onChange={(values) => {
        // The block in the grid follows what is typed.
        if (values.days !== times.days) onTimes({ from: Math.floor(times.from / DAY) * DAY + (values.days ? 0 : 9 * 3_600_000), to: values.days ? (Math.floor(times.from / DAY) + 1) * DAY : Math.floor(times.from / DAY) * DAY + 10 * 3_600_000, days: values.days === true });
      }}
      onSave={async (values) => {
        const fields = toFields(values, { ...start, title: null }, times);
        delete fields.start;
        delete fields.end;
        const minutes = REMINDERS[String(values.reminder)]?.minutes;
        if (minutes) fields.before = minutes;
        const at: Times = values.days === true
          ? { from: fromDate(String(values.first)) * DAY, to: (fromDate(String(values.last)) + 1) * DAY, days: true }
          : { from: zone.toClock(Number(values.start)), to: zone.toClock(Number(values.end)), days: false };
        try {
          const done = add(client, String(values.calendar ?? into), at, zone, fields);
          onClose();
          await done;
          return undefined;
        } catch (e) {
          say(e instanceof Error ? e.message : 'That did not work');
          return undefined;
        }
      }}
    />
  );
}

/** In the folder of whoever makes it, where only they see it until they share
 * it. */
function NewCalendar({ onClose }: { onClose: () => void }) {
  const client = useClient();
  return (
    <Dialog title="New calendar" onClose={onClose}>
      <Form
        does="Make it" onCancel={onClose} start={{ name: '' }} fields={[{ id: 'name', name: 'Name', holds: 'text', required: true, help: 'It goes in your own folder. Only you see it until you share it.' }]}
        onSave={async ({ name }) => {
          try {
            await client.do('create', { in: refOf(client.me), name: String(name).trim(), kind: 'calendar', rename: true }, { quiet: true }).done;
          } catch (e) {
            return { name: e instanceof Error ? e.message : String(e) };
          }
          onClose();
          return undefined;
        }}
      />
    </Dialog>
  );
}

function Agenda({ events, waits, from, days, hour12, menu, onOpen, above }: { events: readonly Placed[]; waits: boolean; from: DayNumber; days: number; hour12: boolean; menu: Parameters<typeof openMenu<Placed>>[0]['acts']; onOpen: (one: Placed) => void; above?: React.ReactNode }) {
  const { heading } = useWords();
  interface Line { id: string; one: Placed; day: DayNumber }
  const lines = useMemo(() => events.flatMap((one): Line[] => {
    const [first, last] = daysOf(one);
    const out: Line[] = [];
    for (let day = Math.max(first, from); day <= Math.min(last, from + days - 1); day += 1) out.push({ id: `${one.uid}/${day}`, one, day });
    return out;
  }).sort((a, b) => a.day - b.day || Number(b.one.days) - Number(a.one.days) || a.one.from - b.one.from), [events, from, days]);
  const draw = useCallback(({ id, one }: Line): Thing => ({
    id, name: one.title, note: [one.seen.status === 'cancelled' ? 'Cancelled' : one.seen.answer === 'no' ? 'Not going' : one.seen.invited && !one.seen.answer ? 'Not answered' : '', one.days ? 'All day' : `${timeOf(one.from, hour12)} to ${timeOf(one.to, hour12)}`, one.seen.place, one.calendar.name].filter(Boolean).join(', '), tint: one.tint,
  }), [hour12]);
  return (
    <>
      {above}
      {lines.length === 0 ? waits ? <Loading /> : <Nothing title={days === 1 ? 'Nothing on this day' : 'Nothing in the next three months'} icon={CalendarDays} /> : (
        <Browse label="Events" lines={2} things={lines} draw={draw} {...(days > 1 && { group: ({ day }: Line) => heading(day * DAY + 12 * 3_600_000) })} onOpen={({ one }) => onOpen(one)} acts={menu.map((it) => (it === '-' ? it : { id: it.id, icon: it.icon, keys: it.keys, label: String(it.label), fits: ({ one }: Line) => it.fits?.(one) ?? true, not: ({ one }: Line) => it.not?.(one), does: ({ one }: Line) => it.does(one) }))} />
      )}
    </>
  );
}

function Zones({ onClose }: { onClose: () => void }) {
  const beside = useBeside();
  const options = useMemo(() => allZones().map((name) => ({ id: name, name: name.replaceAll('_', ' ').replaceAll('/', ', ') })), []);
  useEffect(() => closeMenu, []);
  return (
    <Dialog title="Another time zone" onClose={onClose}>
      <PickOne label="Beside the hours" options={options} value={beside} clears onPick={(to) => { setBeside(to); onClose(); }} />
    </Dialog>
  );
}
