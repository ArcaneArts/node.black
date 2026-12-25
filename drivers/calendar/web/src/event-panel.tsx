// One event beside the grid: what is known about it, and its form in the same
// place. The grid stays in sight.

import type { AnswerTo } from './types.ts';
import { go, NodeComments, toRef } from '@node-black/app';
import { refToRecord, useAsk, useClient } from '@node-black/client';
import { Act, ActRow, Facts, Form, Go, Heading, Loading, Prose, Section, Tag, Text, useWords, type Values } from '@node-black/ui';
import { CalendarSearch, Pencil, Trash2 } from 'lucide-react';
import { useMemo, useState } from 'react';
import { answer, change, isComing, remove, whichOf } from './change.ts';
import { DAY, type ZoneClock } from './days.ts';
import type { Placed, Reply } from './events.ts';
import { eventFields, REMINDERS, timesToValues, toFields } from './form.ts';
import { timeOf } from './grid/block.tsx';
import { Guests } from './guests.tsx';

const SAID: Record<Reply, string> = { yes: 'Yes', maybe: 'Maybe', no: 'No' };

export const middle = (): { x: number; y: number } => ({ x: innerWidth / 2, y: innerHeight / 3 });

/** `Thu 24 Dec, 9:30 to 10:30`, on the clock of whoever looks. */
export function whenOf(one: Pick<Placed, 'from' | 'to' | 'days'>, hour12: boolean): string {
  const day = (at: number) => new Date(at).toLocaleDateString('en-GB', { weekday: 'short', day: 'numeric', month: 'short', year: 'numeric', timeZone: 'UTC' }).replace(',', '');
  const last = one.days ? one.to - DAY : one.to;
  const same = Math.floor(one.from / DAY) === Math.floor(last / DAY);
  if (one.days) return same ? day(one.from) : `${day(one.from)} to ${day(last)}`;
  return `${day(one.from)}, ${timeOf(one.from, hour12)} to ${same ? '' : `${day(last)}, `}${timeOf(one.to, hour12)}`;
}

export function EventPanel({ one, zone, hour12, onClose, onFindTime }: { one: Placed; zone: ZoneClock; hour12: boolean; onClose: () => void; onFindTime: () => void }) {
  const client = useClient();
  const { me } = client;
  const { clock } = useWords();
  const [edits, setEdits] = useState(false);
  const { seen, calendar } = one;
  const real = !one.light && !isComing(one);
  const { data, loading } = useAsk('call', real ? { ref: calendar.ref, action: 'open', on: seen.id, input: { zone: zone.name, ...(seen.key && { key: seen.key }) } } : null);
  const full = data?.reply as AnswerTo['open'] | undefined;

  const start = useMemo((): Values => {
    const reminder = full?.before === undefined ? 'usual' : Object.entries(REMINDERS).find(([, { minutes }]) => minutes && String(minutes) === String(full.before))?.[0] ?? 'usual';
    return {
      title: one.title, ...timesToValues(one, zone), repeats: full?.rule ? 'other' : 'never', rule: full?.rule_words ?? '',
      place: seen.place ?? '', notes: full?.notes ?? '', url: seen.url ?? '', color: seen.color ?? null, busy: seen.busy, private: seen.private ?? false, reminder,
      more: Boolean(full?.notes ?? seen.url),
    };
  }, [one, full, seen, zone]);

  if (one.light) {
    return (
      <>
        <Heading name={one.title}>{whenOf(one, hour12)}</Heading>
        <Text quiet>In {calendar.name}</Text>
        <ActRow><Act main do={{ label: 'Open', icon: CalendarSearch, does: () => go(toRef(one.home ?? calendar.ref)) }} /></ActRow>
      </>
    );
  }
  if (edits) {
    const onSave = async (values: Values): Promise<Record<string, string> | undefined> => {
      const fields = toFields(values, start, one);
      if (values.reminder !== start.reminder) {
        const minutes = REMINDERS[String(values.reminder)]?.minutes ?? null;
        client.do('call', { ref: calendar.ref, action: 'remind', on: seen.id, input: minutes ? { before: minutes } : {} }, { waits: true });
      }
      if (Object.keys(fields).length === 0) return void setEdits(false);
      // How it repeats is never about one time of it.
      const whole = 'repeats' in fields || 'private' in fields;
      return new Promise((done) => {
        const save = (which: 'one' | 'later' | 'all') => change(client, one, fields, which).then(() => {
          setEdits(false);
          done(undefined);
        }, (e: Error & { wrong?: { field?: string; why?: string } }) => done({ [e.wrong?.field ?? 'title']: e.wrong?.why ?? e.message }));
        if (whole) void save('all');
        else whichOf(one, middle(), save, () => done(undefined));
      });
    };
    return <Form fields={eventFields(one, { fresh: false })} start={start} does="Save" onCancel={() => setEdits(false)} onSave={onSave} />;
  }

  const invited = full?.guests?.some((guest) => guest.user === me) || seen.invited;
  const facts = [
    { name: 'When', value: whenOf(one, hour12) },
    ...(seen.zone && seen.zone !== zone.name && typeof seen.start === 'number' && seen.from ? [{ name: 'There', value: `${seen.from.slice(11, 16)} in ${seen.zone.split('/').pop()?.replaceAll('_', ' ')}` }] : []),
    ...(full?.rule_words ? [{ name: 'Repeats', value: full.rule_words }] : []),
    ...(seen.place ? [{ name: 'Place', value: seen.place }] : []),
    ...(seen.url ? [{ name: 'Link', value: <Go to={seen.url}>{seen.url.replace(/^https?:\/\//, '').slice(0, 40)}</Go> }] : []),
    { name: 'Calendar', value: <Tag tint={one.tint}>{calendar.name}</Tag> },
  ];
  return (
    <>
      <Heading name={one.title}>{seen.status === 'cancelled' ? 'Cancelled' : seen.private ? 'Private. Others see that you are busy.' : undefined}</Heading>
      {invited && (
        <ActRow>
          {(['yes', 'maybe', 'no'] as const).map((said) => (
            <Act key={said} main={seen.answer === said} do={{ label: SAID[said], does: () => whichOf(one, middle(), (which) => answer(client, one, said, which)) }} />
          ))}
        </ActRow>
      )}
      <Facts facts={facts} />
      {full?.notes && <Prose text={full.notes} />}
      {full && <Guests one={one} guests={full.guests ?? []} asks={one.moves && !seen.private && full.organizer === undefined} />}
      {loading && !full && real && <Loading />}
      {one.moves && (
        <ActRow>
          <Act main={!invited} do={{ label: 'Edit', icon: Pencil, keys: 'E', does: () => setEdits(true) }} />
          <Act do={{ label: 'Find a time', icon: CalendarSearch, does: onFindTime }} />
          <Act do={{ label: 'Remove', icon: Trash2, does: () => whichOf(one, middle(), (which) => { remove(client, one, which); onClose(); }) }} />
        </ActRow>
      )}
      {full?.touched !== undefined && <Text quiet>Last changed at {clock(full.touched)}</Text>}
      {/* Of the whole series, like its notes. A notice about one leads here. */}
      {real && <Section title="Comments"><NodeComments node={calendar} about={refToRecord(calendar.ref, 'event', seen.id)} /></Section>}
    </>
  );
}
