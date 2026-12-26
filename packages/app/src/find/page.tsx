// Everything that a search finds, on a page of its own. What was typed and
// chosen is in the address, so it can be linked to, and Back returns to it.

import { type Entry, Problem, Unreachable, useAsk, useClient, useGoing, useNode } from '@node-black/client';
import { Act, ActRow, acts, count, Find, Found, type FoundLine, Go, List, Loading, Nothing, type Once, Screen, Section, Text } from '@node-black/ui';
import { ArrowRight, FolderOpen, Globe, Link2, Search } from 'lucide-react';
import { Fragment, useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { useOfflineStrip } from '../node-screen.tsx';
import { quickNode } from '../quick/node-quick.tsx';
import { go, replace, toRef, toSearch, useRoute } from '../route.ts';
import { useAddress, useGo, useHome, useKinds, useLinks, useMe } from '../setup.tsx';
import { chooseIn } from '../tree/tree.tsx';
import { NOT_YET } from './bar.tsx';
import { useChoices } from './choices.tsx';
import { ahead, type Lines, once, useLines } from './lines.ts';
import { readTyped, type Typed, writeTyped } from './typed.ts';

/** How long somebody rests before the server is asked. */
const REST = 160;
/** How often it looks again while not everything was read. */
const AGAIN = 2500;
const PAGE = 30;

/** The result that was opened last, to come back to it. */
let left: { address: string; id: string } | null = null;

type Line = ReturnType<Lines['line']>;

export function SearchPage() {
  const client = useClient();
  const { query } = useRoute();
  const { online } = useGoing();
  const { line, suggested } = useLines();
  const address = useAddress();
  const strip = useOfflineStrip();
  const goTo = useGo();
  const links = useLinks();
  // In an app for one job it finds what belongs to that, until somebody says
  // otherwise.
  const { own } = useKinds();
  const { name: app } = useHome();
  const wide = query.has('everywhere');
  const only = wide ? undefined : own;
  const [q, inside] = [query.get('q') ?? '', query.get('in')];
  const { data: folder } = useNode(inside);
  const under = useMemo(() => (inside ? { ref: inside, name: folder?.name ?? 'this folder' } : null), [inside, folder?.name]);

  // What is typed is ahead of the address by a moment.
  const [typed, setTyped] = useState<Typed>(() => readTyped(q));
  const sent = useRef(q);
  useEffect(() => {
    if (q === sent.current) return;
    sent.current = q;
    setTyped(readTyped(q));
  }, [q]);
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  useEffect(() => () => clearTimeout(timer.current), []);
  const change = useCallback((next: Typed, to: string | null, wait = 0, everywhere = wide) => {
    setTyped(next);
    clearTimeout(timer.current);
    timer.current = setTimeout(() => {
      sent.current = writeTyped(next);
      replace(toSearch(sent.current, to, everywhere));
    }, wait);
  }, [wide]);
  const narrow = useCallback((to: { on?: Typed['on']; under?: string | null }) => {
    const { in: _, ...others } = typed.on;
    change({ ...typed, on: to.on ?? (to.under ? others : typed.on) }, to.under === undefined ? inside : to.under);
  }, [typed, inside, change]);
  const { filters, chosen } = useChoices({ on: typed.on, under }, narrow, { kinds: only === undefined });

  const input = useMemo(() => (q ? { text: q, ahead: ahead(), limit: PAGE, ...(inside && { under: inside }), ...(only && { kinds: only }) } : null), [q, inside, only]);
  const { data, error } = useAsk('search', input);
  // What was found for one letter less stays until there is something newer.
  const last = useRef(data);
  if (data) last.current = data;
  const shown = input ? (data ?? last.current) : undefined;
  const reading = shown?.reading === true;
  useEffect(() => {
    if (!reading || !input) return;
    const again = setInterval(() => client.again('search', input), AGAIN);
    return () => clearInterval(again);
  }, [reading, input, client]);

  const { data: lately } = useAsk('suggest', input ? null : { text: '', limit: 8, ...(inside && { under: inside }), ...(only && { kinds: only, what: 'nodes' }) });
  const lines = useMemo(() => once(shown?.items ?? []).map(line), [shown, line]);
  const here = toSearch(q, inside, wide);
  const doing = useMemo(() => acts<Line>()('found', {
    open: { label: 'Open', icon: ArrowRight, keys: 'Enter', does: (on) => goTo(on.to) },
    folder: { label: 'Show in folder', icon: FolderOpen, fits: ({ hit }) => hit.entry.above.length > 0, does: ({ hit }) => showIn(hit.entry, address) },
    copy: { label: 'Copy link', icon: Link2, does: (on) => links.copy(toRef(on.hit.ref), 'Link copied. It keeps working if this is moved or renamed.') },
  }), [address, goTo, links]);
  const narrowed = Object.keys(typed.on).length > 0;
  // A step of its own, so Back returns to what the app itself found.
  const everywhere = { label: 'Look everywhere', icon: Globe, does: () => go(toSearch(writeTyped(typed), null, true)) };
  const about = under ? under.name : only ? app : null;

  return (
    <Screen title={about ? `Search ${about}` : own ? 'Search everywhere' : 'Search'} lead={{ icon: Search }} strip={strip} room="reading">
      <Find
        label={about ? `Search in ${about}` : 'Search everything'} focus value={typed.words}
        onFind={(text) => {
          const next = readTyped(text, { typing: true });
          change({ words: next.words, on: { ...typed.on, ...next.on } }, next.on.in ? null : inside, REST);
        }}
        filters={filters} on={chosen}
        onFilter={(on) => { const { in: place, ...rest } = on; narrow({ on: { ...rest, ...(place !== undefined && place !== inside && { in: place }) }, under: place === inside ? inside : null }); }}
      >
        {shown && lines.length > 0 && `${shown.next ? 'More than ' : ''}${count(lines.length, 'result')}`}
      </Find>
      {!input ? <Start lately={(lately ?? []).map(suggested)} under={about ?? undefined} {...(only && { everywhere })} />
        : !shown ? (error instanceof Unreachable || (!online && error) ? <Nothing title="Searching needs a connection" icon={Search}>It works again when you are back online.</Nothing>
          : under && error instanceof Problem && ['no_access', 'not_found'].includes(error.wrong.error) ? <Nothing icon={Search} title="You cannot search in there" act={{ label: 'Search everywhere', does: () => change(typed, null) }}>Whoever sent you here can open that folder, and you cannot.</Nothing>
          : error ? <Nothing title="This did not work">{error.message}</Nothing> : <Loading />)
        : lines.length === 0 ? (
          <Nothing
            icon={Search} title={reading ? 'Nothing found so far' : `Nothing found${about ? ` in ${about}` : ''}`}
            {...(only ? { act: everywhere } : under ? { act: { label: 'Search everywhere', does: () => change(typed, null) } } : narrowed ? { act: { label: 'Search without the filters', does: () => change({ words: typed.words, on: {} }, null) } } : {})}
          >
            {reading ? 'Some things have not been read yet. This page looks again by itself.' : typed.words.trim() === '' ? 'Nothing fits all of the filters.' : typed.words.trim().includes(' ') ? 'Fewer words find more.' : 'The start of a word is enough.'}
          </Nothing>
        ) : (
          <>
            <Found
              label="Results" quick={({ hit }: Line) => quickNode(hit.entry)} lines={lines} acts={[doing.open, doing.folder, '-', doing.copy]} chosen={left?.address === here ? left.id : null}
              onOpen={(one: Line) => { left = { address: here, id: one.id }; }}
              {...(data?.next && input && { onEnd: () => client.more('search', input) })}
            />
            {reading && <Text quiet>{NOT_YET}</Text>}
            {only && !shown.next && <ActRow><Act do={everywhere} /></ActRow>}
            {under && !only && !shown.next && <ActRow><Act plain do={{ label: 'Search everywhere instead', does: () => change(typed, null) }} /></ActRow>}
          </>
        )}
    </Screen>
  );
}

function showIn(entry: Entry, address: ReturnType<typeof useAddress>): void {
  const folder = entry.above.at(-1);
  if (!folder) return;
  chooseIn(folder.ref, entry.ref);
  go(address({ ...folder, above: entry.above.slice(0, -1), kind: 'folder' }));
}

/** Before anything is typed: what this person used last, and what can be typed. */
function Start({ lately, under, everywhere }: { lately: readonly (FoundLine & { note?: string | undefined })[]; under: string | undefined; everywhere?: Once }) {
  const me = useMe();
  const examples = [[`from:${me?.user.handle ?? 'dana'}`, 'for what is yours'], ['has:file', 'for what comes with a file'], ['on:yesterday', 'for a day'], ['"harbor master"', 'for words that belong together'], ['-draft', 'to leave a word out']] as const;
  return (
    <>
      {lately.length > 0 && <Section title={under ? `Lately in ${under}` : 'Lately'} quiet><List label="Lately" rows={lately.map(({ id, name, face, icon, picture, tint, note, to }) => ({ id, name, face, icon, picture, tint, note, to }))} /></Section>}
      <Section title="What can be typed" quiet>
        <Text quiet>
          {examples.map(([typed, says], i) => <Fragment key={typed}>{i > 0 && ', '}<Go to={toSearch(typed)}>{typed}</Go> {says}</Fragment>)}.
        </Text>
      </Section>
      {everywhere && <Section><ActRow><Act do={everywhere} /></ActRow></Section>}
    </>
  );
}
