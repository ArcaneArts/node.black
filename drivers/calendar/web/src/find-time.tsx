// When everybody can: the days of all chosen calendars beside each other, and
// the best times.

import { useAsk, useAskAll } from '@node-black/client';
import { Act, ActRow, Canvas, Dialog, List, Loading, OneOf, type Row, Section, show, SomeOf, Text, tintColor } from '@node-black/ui';
import { Check } from 'lucide-react';
import { useMemo, useState } from 'react';
import type { Listed } from './data.ts';
import { DAY, type DayNumber, HOUR, toDate, type ZoneClock } from './days.ts';
import { timeOf } from './grid/block.tsx';
import { whenOf } from './event-panel.tsx';
import type { Times } from './grid/drag.ts';
import type { AnswerTo } from './types.ts';
import './quick.css';

interface Asks {
  calendars: readonly Listed[];
  /** The first day to look at. */
  day: DayNumber;
  minutes: number;
  zone: ZoneClock;
  hour12: boolean;
  onPick: (times: Times) => void;
}

export function findTime(asks: Asks): void {
  show((close) => <FindTime {...asks} onClose={close} />);
}

const LENGTHS = [15, 30, 60, 120];
const FIRST = 8;
const HOURS = 12;

function FindTime({ calendars, day, minutes, zone, hour12, onPick, onClose }: Asks & { onClose: () => void }) {
  const ours = useMemo(() => calendars.filter((one) => !one.other), [calendars]);
  const [on, setOn] = useState<readonly string[]>(() => ours.filter((one) => !one.hidden).map((one) => one.node.ref));
  const [long, setLong] = useState(LENGTHS.includes(minutes) ? minutes : 60);
  const [at, setAt] = useState(0);
  const window = useMemo(() => ({ from: toDate(day), to: toDate(day + 14), zone: zone.name }), [day, zone]);
  const chosen = useMemo(() => ours.filter((one) => on.includes(one.node.ref)), [ours, on]);
  const answers = useAskAll('call', useMemo(() => chosen.map((one) => ({ ref: one.node.ref, action: 'busy', input: window })), [chosen, window]));
  const busy = answers.map((one) => (one.data?.reply as AnswerTo['busy'] | undefined)?.busy);
  const known = busy.every((one) => one !== undefined);
  const [first, ...others] = chosen;
  const { data } = useAsk('call', first && known ? {
    ref: first.node.ref, action: 'find_time',
    input: { ...window, minutes: long, limit: 6, busy: Object.fromEntries(others.map((one, i) => [one.node.name, busy[i + 1] ?? []])) },
  } : null);
  const times = (data?.reply as AnswerTo['find_time'] | undefined)?.times ?? [];
  const best = times[Math.min(at, times.length - 1)];
  const span = best && { from: zone.toClock(best.start), to: zone.toClock(best.end), days: false };
  const shown = span ? Math.floor(span.from / DAY) : day;
  const share = (clock: number) => Math.min(100, Math.max(0, ((clock - shown * DAY) / HOUR - FIRST) / HOURS * 100));
  const rows = times.map((one, i): Row => ({
    id: String(i), name: whenOf({ from: zone.toClock(one.start), to: zone.toClock(one.end), days: false }, hour12),
    note: one.missing.length === 0 ? 'Everybody can' : `Not free: ${one.missing.map((name) => name || first?.node.name).join(', ')}`,
  }));
  return (
    <Dialog title="Find a time" wide onClose={onClose} foot={best && span && <ActRow><Act main do={{ label: 'Take this one', icon: Check, does: () => { onPick(span); onClose(); } }} /></ActRow>}>
      <OneOf label="How long" value={String(long)} onPick={(to) => setLong(Number(to))} options={LENGTHS.map((one) => ({ id: String(one), name: one < 60 ? `${one} min` : `${one / 60} h` }))} />
      <SomeOf label="Calendars" value={on} onPick={(to) => setOn(to)} options={ours.map((one) => ({ id: one.node.ref, name: one.node.name, tint: one.tint }))} />
      {chosen.length === 0 ? <Text quiet>Choose at least one calendar.</Text> : !known || !data ? <Loading /> : (
        <>
          <Canvas reason="The busy hours of several calendars side by side" label={`Who is busy on ${toDate(shown)}`}>
            <div className="cal-sides">
              {[0, 4, 8, 12].map((hour) => <small key={hour} style={{ top: `${hour / HOURS * 100}%` }}>{timeOf((FIRST + hour) * HOUR, hour12)}</small>)}
              {chosen.map((one, i) => (
                <section key={one.node.ref} style={{ '--own': tintColor(one.tint) } as React.CSSProperties} aria-label={one.node.name}>
                  <h4>{one.node.name}</h4>
                  {busy[i]?.map(([a, b]) => [zone.toClock(a), zone.toClock(b)] as const).filter(([a, b]) => a < (shown + 1) * DAY && b > shown * DAY).map(([a, b]) => <i key={a} style={{ top: `${share(a)}%`, height: `${share(b) - share(a)}%` }} />)}
                </section>
              ))}
              {span && <u style={{ top: `${share(span.from)}%`, height: `${share(span.to) - share(span.from)}%` }} />}
            </div>
          </Canvas>
          <Section title="Best times" quiet>
            {rows.length === 0 ? <Text quiet>No time in the next two weeks.</Text> : <List label="Best times" rows={rows} onOpen={(row: Row) => setAt(Number(row.id))} chosen={String(at)} />}
          </Section>
        </>
      )}
    </Dialog>
  );
}
