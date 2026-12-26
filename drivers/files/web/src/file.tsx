// The page of a file: its contents, what people said about them, and every
// version there was.

import { chooseIn, download, KeepHere, type KindScreen, Lately, NodeComments, NodeScreen, remarkOf, replace, TextPage, useAddress, useDevice, useFoundAt, useKinds, useRoute, useThreads, useVersions, versionAt, WhoHas } from '@node-black/app';
import { type Entry, type Part, partOf, refInto, type Thread, useAsk, useClient, useGoing, useInside, useNode } from '@node-black/client';
import { Act, type ComposeHandle, History, Loading, NotHere, Nothing, Picture, size, Steps, Text, useWidth, useWords } from '@node-black/ui';
import { BookOpen, BookOpenText, Code, Crosshair, Download, Globe, KeyRound, MessageSquare, ScrollText, Table } from 'lucide-react';
import { lazy, type ReactNode, Suspense, useEffect, useMemo, useRef, useState } from 'react';
import { Boxed } from './boxed.tsx';
import { Font } from './font.tsx';
import { framesPdf } from './frames-pdf.ts';
import { Grid } from './grid.tsx';
import { ICONS } from './icons.ts';
import { Inside } from './inside.tsx';
import { isLog } from './log/said.ts';
import { type Place, placeOf } from './places.ts';
import { Player } from './player.tsx';
import { Reading, whyNot } from './reading.tsx';
import { TEXTS, VIEWERS } from './viewers.tsx';
import { cannotDraw, type Drawn, drawnAs, draws, isText, isWord, type What, whatIs, writtenAs } from './what.ts';
import type { Around } from './word-page.tsx';

/** Large, and only for Word files. */
const WordPage = lazy(() => import('./word-page.tsx'));

const WHAT: Readonly<Partial<Record<What, string>>> = { picture: 'Picture', page: 'Document', rich: 'Rich text', video: 'Video', sound: 'Sound', code: 'Code', log: 'Log', env: 'Variables', pdf: 'PDF', web: 'Web page', grid: 'Table', font: 'Font', archive: 'Archive', mailbox: 'Mailbox', people: 'Contacts' };
const ALSO: Readonly<Record<Drawn, string>> = { settings: 'Settings' };
/** The server takes these apart below the file, and nobody waits for all of it as
 * text first. A letter with a film in it is far too long for that. */
const APART = /\.eml$/i;
/** The largest rich text to write in, in bytes. */
const MOST = 1_500_000;
const Pages = lazy(() => import('./pages.tsx'));
/** How far to look for a picture in its folder, for going to the next. */
const FAR = 5000;

/** Where something in an archive is. */
interface Where {
  /** The archive, as it is stored. */
  holder: Entry;
  at: Part & { kind: 'path' };
}

/** A file, or something in an archive, which opens the same way. */
export default function FileScreen({ node, at }: KindScreen) {
  return at.kind === 'path' ? <Within holder={node} at={at} /> : <File node={node} />;
}

function Within({ holder, at }: Where) {
  const ref = refInto(holder.ref, at.path);
  const { data, error } = useNode(ref);
  if (data && !data.holds_nodes) return <File key={ref} node={data} where={{ holder, at }} />;
  return (
    <NodeScreen node={holder} at={at} panel={null}>
      {data ? <Inside holder={holder} folder={ref} not={(why) => <Nothing title={why} />} /> : error ? <NotHere name={at.path.split('/').at(-1) ?? at.path} /> : <Loading />}
    </NodeScreen>
  );
}

function File({ node, where }: { node: Entry; where?: Where }) {
  const { nameOf, viewerOf } = useKinds();
  const client = useClient();
  const address = useAddress();
  const kind = whatIs(node.name);
  // A very large one can only be read. Each letter would take too long.
  const named = kind === 'rich' && (node.bytes ?? 0) > MOST ? 'reading' : kind;
  /** Another driver knows it better, such as the calendar an `.ics`. */
  const drawn = viewerOf(node.name) !== undefined;
  // A name that says nothing: the server knows if it is text. Of a long one the
  // beginning says whether it is a log.
  const short = (node.bytes ?? Infinity) < 400_000;
  const unsure = named === 'other' || /\.(?:txt|text)$/i.test(node.name);
  const probe = useAsk('read', unsure && !drawn ? { ref: node.ref, ...(!short && { to: 16_000 }) } : null);
  const [written, setWritten] = useState(false);
  // Decided once, or the page would change while somebody types.
  const [log, setLog] = useState<boolean | null>(null);
  const says = probe.data?.text;
  if (log === null && typeof says === 'string') setLog(isLog(says));
  // A web page or a CSV can be looked at, and it can be changed like any other
  // text.
  const text = writtenAs(node.name) ?? (drawn || log ? 'plain' : undefined);
  const what = text && written ? text : log ? 'log' : named === 'other' && short && typeof says === 'string' ? 'plain' : named;
  const back = named === 'log' || log ? { label: 'Show the log', icon: ScrollText } : named === 'grid' ? { label: 'Show the table', icon: Table } : named === 'env' ? { label: 'Show the variables', icon: KeyRound } : { label: named === 'web' ? 'Show the page' : 'Show it to read', icon: named === 'web' ? Globe : BookOpenText };
  // The menu of the page is about the archive, and this file is not in it.
  const save = where && <Act quiet do={{ label: 'Download', icon: Download, does: () => download(client.wire.address({ ref: node.ref }, { download: true }), node.name) }} />;
  const turn = text && <Act quiet do={written ? { ...back, does: () => setWritten(false) } : { label: 'Show how it is written', icon: Code, does: () => setWritten(true) }} />;
  const tools = (save || turn) && <>{save}{turn}</>;
  if (isText(what) && unsure && log === null && probe.loading) return <NodeScreen node={where?.holder ?? node} {...(where && { at: where.at })} panel={null}><Loading as="page" /></NodeScreen>;
  if (isText(what)) {
    const up = where?.at.path.split('/').slice(0, -1);
    const as = what === 'code' ? drawnAs(node.name) : undefined;
    const Page = as ? TEXTS[as] : TextPage;
    return (
      <Suspense fallback={<Loading as="page" />}>
        <Page
          key={node.ref} node={node} what={what} called={(as && ALSO[as]) ?? WHAT[named] ?? nameOf(node)} {...(tools && { tools })}
          {...(where && up && { title: node.name, back: { to: address(where.holder, { at: { kind: 'path', path: up.join('/') } }), name: up.at(-1) ?? '' } })}
        />
      </Suspense>
    );
  }
  return <Media node={node} where={where} what={what} probing={named === 'other' && probe.loading} tools={tools} {...(text && { onWritten: () => setWritten(true) })} />;
}

/** Everything that is not text: pictures, video, sound, and what only other
 * programs open. */
function Media({ node, where, what, probing, tools, onWritten }: {
  node: Entry;
  where: Where | undefined;
  what: What;
  probing: boolean;
  tools: ReactNode;
  /** Shows it as text, if it is one. */
  onWritten?: () => void;
}) {
  const client = useClient();
  const address = useAddress();
  const { day } = useWords();
  const { online } = useGoing();
  const device = useDevice();
  const width = useWidth();
  const roomy = width === 'desktop';
  const { nameOf, viewerOf } = useKinds();
  const { query } = useRoute();
  const can = node.rev !== null && !node.trashed && (node.level === 'write' || node.level === 'admin');
  const { versions, index, past, loading: looking, show: showVersion, bringBack } = useVersions(node);
  const last = versions.length - 1;
  const show = (to: number) => { setPlacing(false); showVersion(to); };

  const all = useThreads(node.ref);
  const threads = useMemo(() => all.map((one) => ({ one, place: placeOf(one) })), [all]);
  const found = useFoundAt();
  const [chosen, setChosen] = useState<string | null>(query.get('comment'));
  const [place, setPlace] = useState<Place | null>(null);
  const [placing, setPlacing] = useState(false);
  const [open, setOpen] = useState<boolean | undefined>(query.has('comment') || undefined);
  const composer = useRef<ComposeHandle>(null);
  /** A spot belongs to the picture as it was then. */
  const versionOf = (thread: Thread) => (thread.rev === null ? last : versionAt(versions, thread.rev));
  const choose = (id: string | null) => {
    setChosen(id);
    const thread = threads.find(({ one }) => one.id === id);
    if (thread?.place && 'x' in thread.place) show(versionOf(thread.one));
    if (id) setOpen(true);
  };
  const write = (to: Place | null) => {
    setPlacing(false);
    if (!to) return;
    setPlace(to);
    setChosen(null);
    setOpen(true);
    setTimeout(() => composer.current?.focus(), 60);
  };
  const talks = threads.flatMap(({ one, place: where }) => {
    const [first, ...rest] = one.remarks.map(remarkOf);
    const older = where && 'x' in where && versionOf(one) < last ? versions[versionOf(one)] : undefined;
    return first ? [{ id: one.id, remarks: [first, ...rest] as const, quote: where && 'quote' in where ? where.quote : undefined, note: older && `On the version from ${day(older.at)}` }] : [];
  });
  const pins = threads.flatMap(({ one, place: where }) => {
    const [first] = one.remarks;
    return where && 'x' in where && first && versionOf(one) === index ? [{ id: one.id, who: first.who.user?.id ?? '', text: first.text, ...where }] : [];
  });

  // Pictures can be gone through without leaving.
  const folder = where ? node.ref.slice(0, node.ref.lastIndexOf('/')) : (node.above.at(-1)?.ref ?? null);
  const beside = useInside(what === 'picture' ? folder : null);
  const pictures = useMemo(() => beside.items.filter((one) => one.level !== null && whatIs(one.name) === 'picture' && !one.holds_nodes), [beside.items]);
  const spot = pictures.findIndex((one) => one.ref === node.ref);
  useEffect(() => {
    if (beside.more && beside.items.length < FAR && (spot < 0 || spot > pictures.length - 3)) beside.bringMore();
  }, [beside.more, beside.items.length, spot]);
  /** The picture, or a copy the server makes if this browser cannot draw it. */
  const copyOf = (one: { ref: string }) => client.wire.address({ ref: `${one.ref}/preview.jpg` });
  const srcOf = (one: { ref: string; name: string } | undefined) => one && (draws(one.name) === false ? copyOf(one) : client.wire.address({ ref: one.ref }));
  const [, setTried] = useState(0);
  const [before, after] = spot < 0 ? [] : [srcOf(pictures[spot - 1]), srcOf(pictures[spot + 1])];
  useEffect(() => {
    for (const src of [after, before]) if (src && !src.startsWith('data:')) new Image().src = src;
  }, [before, after]);
  const step = (by: 1 | -1) => {
    const next = pictures[spot + by];
    if (!next || !folder) return;
    chooseIn(folder, next.ref);
    replace(where ? address(where.holder, { at: partOf(next.ref) }) : address(next));
  };

  const nothing = (why: string) => (
    <Nothing icon={ICONS[what]} title={why || (past ? 'No preview of an earlier version' : 'No preview for this kind of file yet')} act={{ label: 'Download', icon: Download, does: () => download(client.wire.address({ ref: node.ref, rev: past?.rev }, { download: true }), node.name) }}>
      It opens in whatever {device.name} uses for it.
    </Nothing>
  );
  /** Its text, where we could show its pages. */
  const [asText, setAsText] = useState(false);
  // On its pages where there is room for them. In an archive, on a phone, and if
  // it cannot be opened that way, its text.
  const [around, setAround] = useState<Around>({});
  const word = isWord(node.name) && !where && node.rev !== null && width !== 'phone' && !asText;
  const src = client.wire.address({ ref: node.ref, rev: past?.rev ?? versions.at(-1)?.rev });
  const Own = viewerOf(node.name);
  const viewer = VIEWERS[what];
  const [framed] = useState(framesPdf);
  /** We draw the pages ourselves, and their text can be read instead. */
  const pages = what === 'pdf' && !(roomy && framed);
  const reading = what === 'reading' || (pages && asText && !past);
  const own = useAsk('read', Own && !APART.test(node.name) ? { ref: node.ref, ...(past && { rev: past.rev }) } : null);
  const body = Own ? (
      APART.test(node.name) ? <Suspense fallback={<Loading />}><Own node={node} text="" /></Suspense>
        : own.error ? nothing(whyNot(own.error)) : !own.data ? <Loading /> : own.data.text === null ? nothing('This is too long to show here.')
        : <Suspense fallback={<Loading />}><Own node={node} text={own.data.text} /></Suspense>
    )
    : what === 'picture' ? (looking ? <Loading /> : past && draws(node.name) === false ? nothing('') : (
      <Picture
        src={draws(node.name) === false ? copyOf(node) : src} name={node.name} {...(draws(node.name) === undefined && !past && { instead: copyOf(node), onInstead: () => { cannotDraw(node.name); setTried((n) => n + 1); } })} pins={pins} chosen={chosen} onChoose={(id) => choose(chosen === id ? null : id)}
        placing={placing} draft={place && 'x' in place ? place : null} onPlace={write}
        {...(!past && { before, after, onStep: step })}
      />
    ))
    : probing ? <Loading />
    : what === 'video' || what === 'sound' ? <Player key={src} src={src} name={node.name} sound={what === 'sound'} {...(!past && { node })} />
    : what === 'web' || (what === 'pdf' && !pages) ? <Boxed key={src} src={what === 'pdf' && found?.page && !past ? `${src}#page=${found.page}` : src} name={node.name} as={what} />
    : viewer && (!past || viewer.past) ? <Suspense fallback={<Loading />}><viewer.Show node={node} holder={where?.holder ?? node} past={past} not={nothing} /></Suspense>
    : what === 'font' ? <Font key={src} src={src} name={node.name} not={nothing} />
    // The rows are always those of the newest version.
    : past && onWritten ? <Nothing icon={ICONS[what]} title="Earlier versions are shown as text" act={{ label: 'Show how it is written', icon: Code, does: onWritten }} />
    : what === 'grid' && !past ? <Grid key={node.ref} node={node} not={(why) => (onWritten ? <Instead does={onWritten} /> : nothing(why))} />
    : word ? <Suspense fallback={<Loading />}><WordPage key={node.ref} node={node} can={can} past={past} onRefused={() => setAsText(true)} onAround={setAround} /></Suspense>
    // The text is always that of the newest version.
    : reading && !past ? <Reading node={node} not={nothing} found={found} />
    : pages ? <Suspense fallback={<Loading />}><Pages key={src} src={src} name={node.name} not={nothing} {...(found?.page && !past && { at: found.page })} /></Suspense>
    : nothing('');

  // A letter in a mailbox has only a number for a name.
  const subject = where && typeof node.facts.subject === 'string' ? node.facts.subject || 'No subject' : undefined;
  const mailbox = where && { kind: 'path' as const, path: where.at.path.split('/').slice(0, -2).join('/') };
  const box = mailbox?.path ? (mailbox.path.split('/').at(-1) ?? '') : (where?.holder.name ?? '');
  return (
    <NodeScreen
      node={where?.holder ?? node} {...(where && { at: where.at })} {...(subject && where && mailbox && { title: subject, back: { to: address(where.holder, mailbox.path ? { at: mailbox } : {}), name: box } })} {...(word && around)} room={word ? 'full' : reading ? 'reading' : what === 'picture' || what === 'video' || what === 'web' || what === 'pdf' || what === 'grid' || viewer?.full ? 'full' : 'normal'}
      tools={(
        <>
          {what === 'picture' && spot >= 0 && pictures.length > 1 && <Steps at={spot} of={beside.more ? undefined : pictures.length} what="picture" onStep={step} />}
          {tools}
          {pages && !past && <Act quiet do={asText ? { label: 'Show the pages', icon: BookOpen, does: () => setAsText(false) } : { label: 'Read it as text', icon: BookOpenText, does: () => setAsText(true) }} />}
        </>
      )}
      foot={versions.length > 0 && <History versions={versions} at={index} onAt={show} onBring={bringBack} not={can ? undefined : 'Needs Write'} offline={!online} {...(word && around.end !== undefined && { end: around.end })} />}
      panel={node.facts.no_comments === true ? null : {
        name: 'Comments', icon: MessageSquare, narrow: 'foot', count: talks.length, onOpen: setOpen, ...(open !== undefined && { open }),
        children: (
          <>
            <NodeComments
              node={node} talks={talks} chosen={chosen} onChoose={choose} ref={composer}
              place={place && { value: place, shown: 'quote' in place ? place.quote : 'On the spot you picked', onNot: () => setPlace(null) }}
              onWritten={() => { setPlace(null); setChosen(null); }}
              tools={what === 'picture' && can && !place && <Act quiet do={{ label: 'Point at a spot in the picture', icon: Crosshair, does: () => { setChosen(null); if (!roomy) setOpen(false); setPlacing(true); } }} />}
            />
            <Lately node={node} most={4} />
            <KeepHere node={node} />
            <WhoHas node={node} />
            <Text quiet small>{WHAT[what] ?? nameOf(node)}{node.bytes !== null && `, ${size(node.bytes)}`}{what === 'picture' && !past && draws(node.name) === false && '. This browser cannot draw it, so you see a copy that the server made. A download gives the original.'}</Text>
          </>
        ),
      }}
    >
      {body}
    </NodeScreen>
  );
}

/** An empty CSV has no rows, and somebody may want to write the first. */
function Instead({ does }: { does: () => void }) {
  useEffect(does, []);
  return <Loading />;
}
