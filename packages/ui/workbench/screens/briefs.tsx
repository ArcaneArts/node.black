// Two screens from BRIEFS.md, built from the docs alone. They are examples to
// copy, and `pnpm lint` reads them like any other screen.

import { Archive, Boxes, HandHelping, KeyRound, LifeBuoy, Pause, Play, Plus, SlidersHorizontal, Trash2, Truck, Undo2 } from 'lucide-react';
import { useCallback, useState } from 'react';
import { Act, acts, type Acts, Browse, count, Dialog, Facts, Feed, type Field, Form, Heading, Headline, type Live, Mark, Nothing, say, Screen, show, Status, Strip, Strong, Switch, type Thing, useWords, type Values, type Who } from '../../src/index.ts';
import { ago, DAY, EVERYONE, HOURS, NOW } from '../sample.tsx';

interface Schedule {
  id: string;
  name: string;
  what: string;
  to: string;
  every: 'hour' | 'night' | 'week';
  keeps: number;
  last: number;
  on: boolean;
  failed?: string;
  running?: number;
}
const EVERY = { hour: 'Every hour', night: 'Every night', week: 'Every week' } as const;
const SCHEDULES: Schedule[] = [
  { id: 'all', name: 'Everything', what: 'Tidewater', to: 'Dana\'s house', every: 'night', keeps: 30, last: ago(8, HOURS), on: true },
  { id: 'mail', name: 'Mail', what: 'support', to: 'Dana\'s house', every: 'hour', keeps: 7, last: ago(40), on: true, running: 0.4 },
  { id: 'photos', name: 'Photos', what: 'photos', to: 'Old laptop', every: 'week', keeps: 90, last: ago(16 * 24, HOURS), on: true, failed: 'Old laptop has not been reached for 9 days' },
  { id: 'legal', name: 'Legal', what: 'legal', to: 'Dana\'s house', every: 'night', keeps: 365, last: ago(3 * 24, HOURS), on: false },
];

export function Backups() {
  const { ago: said } = useWords();
  const [all, setAll] = useState(SCHEDULES);
  const [chosen, setChosen] = useState<string | null>(null);
  const one = all.find((each) => each.id === chosen);
  const failing = all.filter((each) => each.on && each.failed);
  const change = (id: string, to: Partial<Schedule>) => setAll((now) => now.map((each) => (each.id === id ? { ...each, ...to } : each)));

  const fields: Field[] = [
    { id: 'name', name: 'Name', holds: 'text', required: true, example: 'Photos' },
    { id: 'what', name: 'What to copy', holds: { one_of: ['Tidewater', 'photos', 'projects', 'support', 'legal'] }, required: true },
    { id: 'to', name: 'Where to', holds: { one_of: ['Dana\'s house', 'Old laptop'] }, required: true },
    { id: 'every', name: 'How often', holds: { one_of: ['hour', 'night', 'week'] }, required: true, options: { hour: { name: 'Hour' }, night: { name: 'Night' }, week: { name: 'Week' } } },
    { id: 'keeps', name: 'Keep copies for', holds: 'number', unit: 'days', required: true },
  ];
  const edit = (of?: Schedule) => {
    show((close) => (
      <Dialog title={of ? of.name : 'New schedule'} stays onClose={close}>
        <Form
          fields={fields} start={of ? { name: of.name, what: of.what, to: of.to, every: of.every, keeps: of.keeps } : { every: 'night', keeps: 30 }} does={of ? 'Save' : 'Start copying'} onCancel={close}
          onSave={(values: Values) => {
            const next = { name: String(values.name), what: String(values.what), to: String(values.to), every: values.every as Schedule['every'], keeps: Number(values.keeps) };
            if (of) change(of.id, next);
            else setAll((now) => [...now, { ...next, id: String(now.length), last: 0, on: true }]);
            say(of ? `${next.name} is changed` : `${next.name} is copied from now on`);
            close();
          }}
        />
      </Dialog>
    ));
  };
  const schedule = acts<Schedule>()('schedule', {
    run: { label: 'Copy now', icon: Play, not: (on) => (on.running !== undefined ? 'It is copying already' : undefined), does: (on) => { change(on.id, { running: 0.1, on: true }); say(`Copying ${on.name}`, () => change(on.id, on)); } },
    edit: { label: 'Change', icon: SlidersHorizontal, does: edit },
    pause: { label: (on) => (on?.on === false ? 'Go on' : 'Pause'), icon: Pause, does: (on) => { change(on.id, { on: !on.on }); say(on.on ? `${on.name} is paused` : `${on.name} goes on`, () => change(on.id, on)); } },
    remove: { label: 'Remove', icon: Trash2, keys: 'Backspace', does: (on) => { setAll(all.filter((each) => each !== on)); say(`${on.name} is not copied any more. The copies stay.`, () => setAll(all)); } },
  });
  const scheduleActs: Acts<Schedule> = [schedule.run, schedule.edit, schedule.pause, '-', schedule.remove];
  const liveOf = (each: Schedule): Live => (!each.on ? { tone: 'quiet', text: 'Paused' } : each.running !== undefined ? { tone: 'moving', text: 'Copying', progress: each.running } : each.failed ? { tone: 'trouble', text: each.failed } : { tone: 'quiet', text: each.last ? `Worked ${said(each.last)}` : 'First copy tonight' });
  const draw = (each: Schedule): Thing => ({ id: each.id, name: each.name, icon: Archive, dim: !each.on, live: liveOf(each), note: `${EVERY[each.every]} to ${each.to}` });

  return (
    <Screen
      title="Backups" main={<Act main do={{ label: 'New schedule', icon: Plus, does: () => edit() }} />}
      panel={one && {
        name: one.name, icon: Archive, children: (
          <>
            <Heading lead={{ icon: Archive }} name={one.name}>{one.what} to {one.to}</Heading>
            <Status live={liveOf(one)} />
            <Switch name="Copying" note={EVERY[one.every]} on={one.on} onSwitch={() => schedule.pause.does(one)} />
            <Facts facts={[{ name: 'Keeps', value: count(one.keeps, 'day') }, { name: 'Last copy', value: one.last ? said(one.last) : 'None yet' }]} />
            <Feed title="Copies" happened={one.last ? Array.from({ length: 6 }, (_, i) => ({ id: String(i), who: 'dana', did: i === 0 && one.failed ? 'tried and could not reach it' : 'copied 1.2 GB', at: one.last - i * DAY })) : []} />
          </>
        ),
      }}
    >
      {all.length === 0 ? <Nothing title="Nothing is copied yet" icon={Archive} act={{ label: 'New schedule', icon: Plus, does: () => edit() }}>If this server breaks, everything on it is gone.</Nothing> : (
        <>
          {failing[0] ? <Strip tone="trouble" title={`${failing[0].name} is not being copied.`} act={{ label: 'Try now', does: () => failing[0] && schedule.run.does(failing[0]) }}>{failing[0].failed}. The last copy is from {said(failing[0].last)}.</Strip> : <Headline><Strong>Everything</Strong> was <Mark>copied last night</Mark>.</Headline>}
          <Browse
            label="Schedules" things={all} draw={draw} looks acts={scheduleActs} chosen={chosen} onChoose={(each) => setChosen(each.id)} onOpen={edit} swipe={{ left: 'schedule.pause' }}
            columns={[
              { id: 'now', name: 'Right now', size: 'long', matters: 9, of: (each) => <Status live={liveOf(each)} /> },
              { id: 'every', name: 'How often', matters: 6, of: (each) => EVERY[each.every] },
              { id: 'to', name: 'To', matters: 5, of: (each) => each.to },
              { id: 'keeps', name: 'Keeps', size: 'number', matters: 3, of: (each) => count(each.keeps, 'day') },
            ]}
          />
        </>
      )}
    </Screen>
  );
}

interface Lent {
  id: string;
  name: string;
  is: 'jacket' | 'key' | 'trailer';
  who?: Who;
  since?: number;
  due?: number;
}
const IS = { jacket: LifeBuoy, key: KeyRound, trailer: Truck } as const;
const THINGS: Lent[] = [
  { id: 'trailer', name: 'Trailer', is: 'trailer', who: { name: 'Noor Aziz', address: 'noor@gullrock.example' }, since: NOW - 9 * DAY, due: NOW - 2 * DAY },
  { id: 'k1', name: 'Key to the old boathouse', is: 'key', who: 'lee', since: NOW - 40 * DAY },
  { id: 'j4', name: 'Life jacket 4, large', is: 'jacket', who: 'dana', since: NOW - DAY, due: NOW + 2 * HOURS },
  { id: 'j7', name: 'Life jacket 7, child', is: 'jacket', who: { name: 'Milo Brandt' }, since: NOW - 3 * HOURS, due: NOW + 6 * DAY },
  { id: 'j1', name: 'Life jacket 1, large', is: 'jacket' }, { id: 'j2', name: 'Life jacket 2, medium', is: 'jacket' }, { id: 'j3', name: 'Life jacket 3, medium', is: 'jacket' }, { id: 'k2', name: 'Key to the crane', is: 'key' },
];

export function Lending() {
  const { ago: said, day } = useWords();
  const [all, setAll] = useState(THINGS);
  const put = (id: string, to: Partial<Lent>) => setAll((now) => now.map((one) => (one.id === id ? { id: one.id, name: one.name, is: one.is, ...to } : one)));
  const state = useCallback((one: Lent) => (!one.who ? 'Here' : one.due !== undefined && one.due < NOW ? 'Late' : 'Lent out'), []);
  const lend = (one: Lent) => {
    show((close) => (
      <Dialog title={`Lend ${one.name}`} stays onClose={close}>
        <Form
          fields={[
            { id: 'to', name: 'To', holds: { one_of: ['here', 'else'] }, options: { here: { name: 'Someone here' }, else: { name: 'Someone else' } } },
            { id: 'who', name: 'Who', holds: 'user', people: EVERYONE, required: true, when: (now) => now.to !== 'else' },
            { id: 'name', name: 'Name', holds: 'text', required: true, when: (now) => now.to === 'else' },
            { id: 'address', name: 'Mail', holds: 'text', help: 'To remind them when it is late', when: (now) => now.to === 'else' },
            { id: 'due', name: 'Back by', holds: 'time' },
          ]}
          start={{ to: 'here' }} does="Lend it" onCancel={close}
          onSave={(now) => {
            const who: Who = now.to === 'else' ? { name: String(now.name), ...(now.address && { address: String(now.address) }) } : String(now.who);
            put(one.id, { who, since: NOW, ...(typeof now.due === 'number' && { due: now.due }) });
            say(`${one.name} is lent out`, () => put(one.id, one));
            close();
          }}
        />
      </Dialog>
    ));
  };
  const thing = acts<Lent>()('lent', {
    back: { label: 'It is back', icon: Undo2, fits: (on) => on.who !== undefined, does: (on) => { put(on.id, {}); say(`${on.name} is back`, () => put(on.id, on)); } },
    lend: { label: 'Lend', icon: HandHelping, fits: (on) => on.who === undefined, does: lend },
    more: { label: 'A week more', icon: SlidersHorizontal, fits: (on) => on.due !== undefined, does: (on) => { put(on.id, { ...on, due: Math.max(on.due ?? NOW, NOW) + 7 * DAY }); say(`${on.name} is due a week later`, () => put(on.id, on)); } },
  });
  const nameOf = (who: Who) => (typeof who === 'string' ? who[0]?.toUpperCase() + who.slice(1) : who.name);
  const draw = (one: Lent): Thing => ({
    id: one.id, name: one.name, ...(one.who ? { face: one.who } : { icon: IS[one.is] }),
    ...(one.who && { note: `${nameOf(one.who)}, since ${said(one.since ?? NOW)}` }),
    ...(state(one) === 'Late' && one.due ? { live: { tone: 'attention', text: `${nameOf(one.who ?? '')}, due ${day(one.due)}` } } : {}),
  });
  const order = ['Late', 'Lent out', 'Here'];
  const sorted = all.toSorted((a, b) => order.indexOf(state(a)) - order.indexOf(state(b)) || (a.due ?? Infinity) - (b.due ?? Infinity));
  const late = sorted.filter((one) => state(one) === 'Late');
  return (
    <Screen title="Lending" main={<Act main do={{ label: 'New thing', icon: Plus, does: () => say('A form for something new') }} />}>
      {all.length === 0 ? <Nothing title="Nothing to lend yet" icon={Boxes} /> : (
        <>
          <Headline>{count(all.filter((one) => one.who).length, 'thing')} lent out{late.length > 0 ? <>, and <Mark full>{late.length} late</Mark></> : ''}.</Headline>
          <Browse
            label="Things" things={sorted} draw={draw} group={state} acts={[thing.back, thing.lend, thing.more]} onOpen={(one) => (one.who ? thing.back.does(one) : lend(one))} swipe={{ right: 'lent.back' }}
            columns={[
              { id: 'who', name: 'Who', matters: 9, of: (one) => (one.who ? nameOf(one.who) : '') },
              { id: 'since', name: 'Since', matters: 4, of: (one) => (one.since ? said(one.since) : '') },
              { id: 'due', name: 'Back by', matters: 8, of: (one) => (one.due === undefined ? '' : state(one) === 'Late' ? <Status live={{ tone: 'attention', text: day(one.due) }} /> : day(one.due)) },
            ]}
          />
        </>
      )}
    </Screen>
  );
}
