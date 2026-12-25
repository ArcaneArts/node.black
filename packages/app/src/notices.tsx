// What somebody should know, newest first, and how much of it they want to
// hear.

import { type Notice, type Day, type NoticeSettings, type Said, type Tell, useAsk, useDo, useGoing, useList } from '@node-black/client';
import { Act, ActRow, type Acts, Browse, Dialog, Form, List, Loading, Nothing, type Row, say, Screen, Section, show, Strip, type Thing, useWords } from '@node-black/ui';
import { AtSign, Bell, BellOff, Check, CheckCheck, CloudAlert, HardDrive, KeyRound, MessageSquare, Moon, Share2, TriangleAlert, UserRound, VenetianMask } from 'lucide-react';
import { Suspense, useCallback, useEffect, useMemo, useState } from 'react';
import { useOfflineStrip, useSaid } from './node-screen.tsx';
import { go, toRef } from './route.ts';
import { load, useHome, useKinds, useMe, useSetup } from './setup.tsx';
import { plainly } from './text.tsx';

const ICONS = { asked: KeyRound, shared: Share2, mentioned: AtSign, commented: MessageSquare, impersonated: VenetianMask, transferred: UserRound, filling: HardDrive, stuck: TriangleAlert, away: CloudAlert, driver: Bell } as const satisfies Record<Notice['what'], unknown>;

/** A notice in two lines: who did what, and then where, when and in which words.
 * Drivers write their sentences differently. Some begin with who it was, some
 * with what it is about, and some are only what somebody wrote. */
export function linesOf(one: Notice, said: (said: Said) => string, when: string): { name: string; note: string } {
  const { text } = one.said.values;
  const words = typeof text === 'string' ? plainly(text).trim() : '';
  const who = one.who?.user?.name;
  const bare = one.said.text.replace(/:?\s*\{text\}\s*$/, '');
  const does = said({ ...one.said, text: bare });
  const name = bare === '' ? (who && who === one.name ? `${who} wrote to you` : words)
    : who && !/^\{(who|title)\}/.test(bare) && !one.said.who ? `${who} ${does}` : does;
  return {
    name: `${name || who || one.name || 'node.black'}${one.times > 1 ? `, ${one.times} times` : ''}`,
    note: [
      // Often the first line has these already.
      one.name && one.name !== who && !name.includes(one.name) ? one.name : undefined,
      who && !name.includes(who) ? who : undefined,
      when,
      words && !name.includes(words) ? `"${words}"` : undefined,
    ].filter(Boolean).join(' · '),
  };
}

/** All of them, or in an app for one job those about its own kinds. Seeing them
 * there says nothing about the others. */
export function Notices() {
  const act = useDo();
  const said = useSaid();
  const { clock, heading } = useWords();
  const { online } = useGoing();
  const me = useMe();
  const { own } = useKinds();
  const home = useHome();
  const of = useMemo(() => (own ? { kinds: own } : {}), [own]);
  const { items, more, bringMore, loading } = useList('notices', { limit: 100, ...of });
  const { data: settings } = useAsk('get_notice_settings', {});
  const fresh = items.some((one) => !one.seen);
  const see = useCallback((ids: string[] | null) => { act('see_notices', { ...(ids && { ids }), ...of }); }, [act, of]);
  const draw = useCallback((one: Notice): Thing => ({
    id: one.id, ...linesOf(one, said, clock(one.at)), fresh: !one.seen,
    ...(one.who?.user ? { face: one.who.user.id } : { icon: ICONS[one.what] }),
    ...((one.what === 'stuck' || one.what === 'away') && { live: { tone: 'trouble', text: `${said(one.said)} · ${clock(one.at)}` } as const }),
  }), [said, clock]);
  const open = (one: Notice) => {
    if (!one.seen) see([one.id]);
    if (one.file) return void show((close) => <Brought notice={one} onClose={close} />);
    if (!one.ref) return;
    // What a program on your own account may do is on your own page.
    if (one.what === 'asked' && me && one.who?.user?.id === me.user.id) return go(toRef(`node:${me.user.id}`));
    // Whoever is asked for access wants to give it, and not only to look.
    if (one.what === 'asked') return go(`${toRef(one.ref)}?share=${one.ref}`);
    go(toRef(one.ref));
  };
  const acts = useMemo((): Acts<Notice> => [
    { id: 'notice.open', label: 'Open', icon: Check, fits: (on) => on.ref !== null || on.file !== null, does: open },
    { id: 'notice.seen', label: 'Mark as seen', icon: Check, fits: (on) => !on.seen, does: (on) => see([on.id]) },
    '-',
    {
      id: 'notice.less', label: (on) => `Only what is about me, from ${on?.name && on.name.length < 30 ? on.name : 'here'}`, icon: BellOff, fits: (on) => on.ref !== null, not: () => (online ? undefined : 'Needs a connection'),
      does: (on) => { act('silence', { ref: on.ref ?? '', tell: 'mine' }); say(`From ${on.name} you hear what is about you`, () => { act('silence', { ref: on.ref ?? '', tell: null }); }); },
    },
    {
      id: 'notice.none', label: (on) => `Nothing from ${on?.name && on.name.length < 30 ? on.name : 'here'}`, icon: BellOff, fits: (on) => on.ref !== null, not: () => (online ? undefined : 'Needs a connection'),
      does: (on) => { act('silence', { ref: on.ref ?? '', tell: 'nothing' }); say(`${on.name} is quiet now`, () => { act('silence', { ref: on.ref ?? '', tell: null }); }); },
    },
  ], [act, see, online]);
  const isQuiet = settings?.until != null || (settings?.hours.length ?? 0) > 0 || (settings?.nodes.length ?? 0) > 0;
  return (
    <Screen
      title="Notices" strip={useOfflineStrip()}
      tools={<Act quiet do={{ label: 'What you hear about', icon: isQuiet ? BellOff : Bell, does: showQuiet }} />}
      {...(fresh && { main: <Act do={{ label: 'Mark all as seen', icon: CheckCheck, does: () => see(null) }} /> })}
    >
      {settings?.until != null && <Strip tone="quiet" act={{ label: 'Listen again', does: () => { act('set_quiet', { hours: settings.hours, until: null }); } }}>Quiet until {clock(settings.until)}. New ones wait here.</Strip>}
      <MayTell />
      {loading ? <Loading /> : items.length === 0 ? <Nothing title="Nothing yet" icon={Bell}>{own ? `What you should know about ${home.name} shows up here. Everything else is in node.black.` : 'When somebody mentions you, shares something, or asks you for access, it shows up here.'}</Nothing> : (
        <Browse label="Notices" lines={2} things={items} draw={draw} group={(one) => heading(one.at)} acts={acts} onOpen={open} onEnd={() => { if (more) bringMore(); }} swipe={{ right: 'notice.seen' }} />
      )}
    </Screen>
  );
}

/** A phone shows notices only once somebody said it may. */
function MayTell() {
  const { tells } = useSetup();
  const [may, setMay] = useState<'yes' | 'no' | 'ask'>('yes');
  useEffect(() => { void tells?.may().then(setMay, () => {}); }, [tells]);
  if (!tells || may === 'yes') return null;
  return may === 'ask'
    ? <Strip tone="quiet" act={{ label: 'Turn on', does: () => { void tells.ask().then(setMay, () => {}); } }}>This phone does not tell you about these while the app is closed.</Strip>
    : <Strip tone="quiet">This phone does not tell you about these while the app is closed. Its settings can change that.</Strip>;
}

/** What came with a notice. Its driver draws it, and otherwise it leads to what
 * it is about. */
function Brought({ notice, onClose }: { notice: Notice; onClose: () => void }) {
  const { drivers } = useSetup();
  const said = useSaid();
  const { data, error } = useAsk('read_notice', { id: notice.id });
  const text = data?.text ?? null;
  const own = text === null ? undefined : drivers.find((one) => one.brought?.fits(text))?.brought;
  const elsewhere = error !== undefined || data !== undefined && !own;
  useEffect(() => {
    if (!elsewhere) return;
    onClose();
    if (notice.ref) go(toRef(notice.ref));
  }, [elsewhere, notice.ref, onClose]);
  const Own = own && load(own.body);
  return (
    <Dialog title={`${notice.who?.user?.name ?? notice.name ?? ''} ${said(notice.said)}`.trim()} onClose={onClose}>
      {Own && text !== null ? <Suspense fallback={<Loading />}><Own notice={notice} text={text} onClose={onClose} /></Suspense> : <Loading />}
    </Dialog>
  );
}

const HOUR = 3_600_000;
const TELL = { all: 'Everything', mine: 'Only what is about you', nothing: 'Nothing' } as const satisfies Record<Tell, string>;

export const showQuiet = (): void => { show((close) => <Quiet onClose={close} />); };

function Quiet({ onClose }: { onClose: () => void }) {
  const act = useDo();
  const { data } = useAsk('get_notice_settings', {});
  const { since } = useGoing();
  const { midnight, clock } = useWords();
  if (!data) return <Dialog title="What you hear about" onClose={onClose}><Loading /></Dialog>;
  const now = since || Date.now();
  const until = (at: number, name: string) => { act('set_quiet', { hours: data.hours, until: at }); say(`Quiet ${name}`, () => { act('set_quiet', { hours: data.hours, until: data.until }); }); onClose(); };
  return (
    <Dialog title="What you hear about" onClose={onClose}>
      <Section title="Quiet for a while" quiet>
        {data.until !== null ? <Strip tone="quiet" act={{ label: 'Listen again', does: () => { act('set_quiet', { hours: data.hours, until: null }); } }}>Quiet until {clock(data.until)}.</Strip> : (
          <ActRow>
            <Act do={{ label: 'For an hour', icon: Moon, does: () => until(now + HOUR, 'for an hour') }} />
            <Act do={{ label: 'Until tomorrow', does: () => until(midnight(now) + 32 * HOUR, 'until tomorrow at 8') }} />
          </ActRow>
        )}
      </Section>
      <Section title="Quiet every day" quiet><Hours settings={data} /></Section>
      {data.nodes.length > 0 && (
        <Section title="With a choice of their own" quiet>
          <List
            label="With a choice of their own" rows={data.nodes.map((one): Row => ({ id: one.node.ref, name: one.node.name, end: TELL[one.tell], to: toRef(one.node.ref) }))}
            acts={[{ id: 'quiet.back', label: 'Like the rest again', icon: Bell, does: (row: Row) => { act('silence', { ref: row.id, tell: null }); } }]}
          />
        </Section>
      )}
    </Dialog>
  );
}

const WEEK = ['monday', 'tuesday', 'wednesday', 'thursday', 'friday'] as const;
const DAYS = { 'Every day': [...WEEK, 'saturday', 'sunday'], 'Monday to Friday': WEEK, 'Weekends': ['saturday', 'sunday'] } as const satisfies Record<string, readonly Day[]>;
const AT = Array.from({ length: 24 }, (_, i) => `${String(i).padStart(2, '0')}:00`);

function Hours({ settings }: { settings: NoticeSettings }) {
  const act = useDo();
  // The screen knows one span. Several can be set by an app or an AI.
  const [hours] = settings.hours;
  const when = hours && (Object.keys(DAYS) as (keyof typeof DAYS)[]).find((one) => DAYS[one].length === hours.days.length && DAYS[one].every((day) => hours.days.includes(day)));
  const from = hours ? AT[Math.floor(hours.from / 60)] : undefined;
  const to = hours ? AT[Math.floor(hours.to / 60)] : undefined;
  return (
    <Form
      key={`${when}-${from}-${to}`} fields={[{ id: 'when', name: 'On', holds: { one_of: Object.keys(DAYS) } }, { id: 'from', name: 'From', holds: { one_of: AT } }, { id: 'to', name: 'Until', holds: { one_of: AT } }]} start={{ when: when ?? 'Every day', ...(from && { from }), ...(to && { to }) }} does="Save"
      onSave={async ({ when: on, from: start, to: end }) => {
        const both = typeof start === 'string' && typeof end === 'string';
        if (!both && (start || end)) return { [start ? 'to' : 'from']: 'Pick both, or neither' };
        const days = DAYS[on as keyof typeof DAYS] ?? DAYS['Every day'];
        await act('set_quiet', { until: settings.until, hours: both ? [{ days: [...days], from: AT.indexOf(start) * 60, to: AT.indexOf(end) * 60 }] : null }).done;
        say(both ? `Quiet from ${start} until ${end}` : 'No quiet hours');
      }}
    />
  );
}
