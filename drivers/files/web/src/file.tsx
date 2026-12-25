// The page of a file: its contents, what people said about them, and every
// version there was.

import { chooseIn, download, KeepHere, type KindScreen, Lately, NodeComments, NodeScreen, replace, TextPage, useAddress, useDevice, useFoundAt, useKinds, useRoute, useThreads, useVersions, versionAt, WhoHas } from '@node-black/app';
import { type Entry, type Thread, useAsk, useClient, useGoing, useInside } from '@node-black/client';
import { Act, type ComposeHandle, History, Loading, Nothing, Picture, size, Steps, Text, useWidth, useWords } from '@node-black/ui';
import { Code, Crosshair, Download, Globe, MessageSquare } from 'lucide-react';
import { type ReactNode, useEffect, useMemo, useRef, useState } from 'react';
import { Boxed } from './boxed.tsx';
import { ICONS } from './icons.ts';
import { type Place, placeOf } from './places.ts';
import { Player } from './player.tsx';
import { Reading } from './reading.tsx';
import { isText, type What, whatIs } from './what.ts';

const WHAT: Readonly<Partial<Record<What, string>>> = { picture: 'Picture', page: 'Document', video: 'Video', sound: 'Sound', code: 'Code', pdf: 'PDF', web: 'Web page' };
/** How far to look for a picture in its folder, for going to the next. */
const FAR = 5000;

export default function File({ node }: KindScreen) {
  const { nameOf } = useKinds();
  const named = whatIs(node.name);
  // A name that says nothing: the server knows if it is text.
  const probe = useAsk('read', named === 'other' && (node.bytes ?? Infinity) < 400_000 ? { ref: node.ref } : null);
  const [written, setWritten] = useState(false);
  // A web page can be looked at, and it can be changed like any other text.
  const what = named === 'other' && typeof probe.data?.text === 'string' ? 'plain' : named === 'web' && written ? 'code' : named;
  const tools = named === 'web' && <Act quiet do={written ? { label: 'Show the page', icon: Globe, does: () => setWritten(false) } : { label: 'Show how it is written', icon: Code, does: () => setWritten(true) }} />;
  if (isText(what)) return <TextPage key={node.ref} node={node} what={what} called={WHAT[named] ?? nameOf(node)} {...(tools && { tools })} />;
  return <Media node={node} what={what} probing={named === 'other' && probe.loading} tools={tools} />;
}

/** Everything that is not text: pictures, video, sound, and what only other
 * programs open. */
function Media({ node, what, probing, tools }: { node: Entry; what: What; probing: boolean; tools: ReactNode }) {
  const client = useClient();
  const address = useAddress();
  const { day } = useWords();
  const { online } = useGoing();
  const device = useDevice();
  const roomy = useWidth() === 'desktop';
  const { nameOf } = useKinds();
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
    const [first, ...rest] = one.remarks.map((each) => ({ id: each.id, who: each.who.user?.id ?? '', at: each.at, text: each.text }));
    const older = where && 'x' in where && versionOf(one) < last ? versions[versionOf(one)] : undefined;
    return first ? [{ id: one.id, remarks: [first, ...rest] as const, quote: where && 'quote' in where ? where.quote : undefined, note: older && `On the version from ${day(older.at)}` }] : [];
  });
  const pins = threads.flatMap(({ one, place: where }) => {
    const [first] = one.remarks;
    return where && 'x' in where && first && versionOf(one) === index ? [{ id: one.id, who: first.who.user?.id ?? '', text: first.text, ...where }] : [];
  });

  // Pictures can be gone through without leaving.
  const folder = node.above.at(-1)?.ref ?? null;
  const beside = useInside(what === 'picture' ? folder : null);
  const pictures = useMemo(() => beside.items.filter((one) => one.level !== null && whatIs(one.name) === 'picture' && !one.holds_nodes), [beside.items]);
  const spot = pictures.findIndex((one) => one.ref === node.ref);
  useEffect(() => {
    if (beside.more && beside.items.length < FAR && (spot < 0 || spot > pictures.length - 3)) beside.bringMore();
  }, [beside.more, beside.items.length, spot]);
  const srcOf = (one: { ref: string } | undefined) => one && client.wire.address({ ref: one.ref });
  const [before, after] = spot < 0 ? [] : [srcOf(pictures[spot - 1]), srcOf(pictures[spot + 1])];
  useEffect(() => {
    for (const src of [after, before]) if (src && !src.startsWith('data:')) new Image().src = src;
  }, [before, after]);
  const step = (by: 1 | -1) => {
    const next = pictures[spot + by];
    if (!next || !folder) return;
    chooseIn(folder, next.ref);
    replace(address(next));
  };

  const nothing = (why: string) => (
    <Nothing icon={ICONS[what]} title={why || (past ? 'No preview of an earlier version' : 'No preview for this kind of file yet')} act={{ label: 'Download', icon: Download, does: () => download(client.wire.address({ ref: node.ref, rev: past?.rev }, { download: true }), node.name) }}>
      It opens in whatever {device.name} uses for it.
    </Nothing>
  );
  const src = client.wire.address({ ref: node.ref, rev: past?.rev ?? versions.at(-1)?.rev });
  const body = what === 'picture' ? (looking ? <Loading /> : (
      <Picture
        src={src} name={node.name} grow={node.ref} pins={pins} chosen={chosen} onChoose={(id) => choose(chosen === id ? null : id)}
        placing={placing} draft={place && 'x' in place ? place : null} onPlace={write}
        {...(!past && { before, after, onStep: step })}
      />
    ))
    : probing ? <Loading />
    : what === 'video' || what === 'sound' ? <Player src={src} name={node.name} sound={what === 'sound'} />
    : what === 'web' || (what === 'pdf' && roomy) ? <Boxed key={src} src={what === 'pdf' && found?.page && !past ? `${src}#page=${found.page}` : src} name={node.name} as={what} />
    // Phones show the first page of a PDF, or nothing. Its text is better. The
    // text is always that of the newest version.
    : (what === 'reading' || what === 'pdf') && !past ? <Reading node={node} not={nothing} found={found} />
    : nothing('');

  return (
    <NodeScreen
      node={node} room={what === 'reading' || (what === 'pdf' && !roomy) ? 'reading' : what === 'picture' || what === 'video' || what === 'web' || what === 'pdf' ? 'full' : 'normal'}
      {...(tools ? { tools } : {})}
      {...(what === 'picture' && spot >= 0 && pictures.length > 1 && { tools: <Steps at={spot} of={beside.more ? undefined : pictures.length} what="picture" onStep={step} /> })}
      foot={versions.length > 0 && <History versions={versions} at={index} onAt={show} onBring={bringBack} not={can ? undefined : 'Needs Write'} offline={!online} />}
      panel={{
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
            <Text quiet small>{WHAT[what] ?? nameOf(node)}{node.bytes !== null && `, ${size(node.bytes)}`}</Text>
          </>
        ),
      }}
    >
      {body}
    </NodeScreen>
  );
}
