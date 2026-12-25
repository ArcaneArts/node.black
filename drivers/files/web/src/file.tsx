// The page of a file: its contents, what people said about them, and every
// version there was.

import { chooseIn, download, KeepHere, type KindScreen, Lately, NodeComments, NodeScreen, replace, useAddress, useDevice, useKinds, useRoute, useSaid, WhoHas, withQuery } from '@node-black/app';
import { type Entry, type Part, partOf, refInto, type Thread, useAsk, useClient, useDo, useGoing, useInside, useList, useNode } from '@node-black/client';
import { type Editor, EditorBar } from '@node-black/editor';
import { Act, Canvas, type ComposeHandle, History, Loading, NotHere, Nothing, Picture, say, size, Status, Steps, Text, useWidth, useWords } from '@node-black/ui';
import { Code, Crosshair, Download, Globe, MessageSquare, Table } from 'lucide-react';
import { useEffect, useMemo, useRef, useState } from 'react';
import { Boxed } from './boxed.tsx';
import { Font } from './font.tsx';
import { Grid } from './grid.tsx';
import { ICONS } from './icons.ts';
import { Inside } from './inside.tsx';
import { type Place, placeOf } from './places.ts';
import { Player } from './player.tsx';
import { Reading } from './reading.tsx';
import { type FileVersion, versionAt, versionsOf } from './versions.ts';
import { isText, isWritten, type What, whatIs } from './what.ts';
import { type Saving, Words } from './words.tsx';

const WHAT: Readonly<Partial<Record<What, string>>> = { picture: 'Picture', page: 'Document', video: 'Video', sound: 'Sound', code: 'Code', pdf: 'PDF', web: 'Web page', grid: 'Table', font: 'Font', archive: 'Archive' };
const NONE: readonly FileVersion[] = [];
/** How far to look for a picture in its folder, for going to the next. */
const FAR = 5000;

/** A file, or something in an archive, which opens the same way. */
export default function FileScreen({ node, at }: KindScreen) {
  return at.kind === 'path' ? <Within holder={node} at={at} path={at.path} /> : <File node={node} />;
}

function Within({ holder, at, path }: { holder: Entry; at: Part; path: string }) {
  const ref = refInto(holder.ref, path);
  const { data, error } = useNode(ref);
  if (data && !data.holds_nodes) return <File key={ref} node={data} holder={holder} at={at} />;
  return (
    <NodeScreen node={holder} at={at} panel={null}>
      {data ? <Inside holder={holder} folder={ref} not={(why) => <Nothing title={why} />} /> : error ? <NotHere name={path.split('/').at(-1) ?? path} /> : <Loading />}
    </NodeScreen>
  );
}

function File({ node, holder, at }: {
  node: Entry;
  /** The archive it is in, and where. */
  holder?: Entry;
  at?: Part;
}) {
  const client = useClient();
  const act = useDo();
  const address = useAddress();
  const said = useSaid();
  const { moment, day } = useWords();
  const { online } = useGoing();
  const device = useDevice();
  const roomy = useWidth() === 'desktop';
  const { nameOf } = useKinds();
  const { query } = useRoute();
  /** Something a driver lists has no versions of its own here. */
  const stored = node.rev !== null;
  const can = stored && !node.trashed && (node.level === 'write' || node.level === 'admin');
  const named = whatIs(node.name);
  // A name that says nothing: the server knows if it is text.
  const probe = useAsk('read', named === 'other' && (node.bytes ?? Infinity) < 400_000 ? { ref: node.ref } : null);
  const [written, setWritten] = useState(false);
  // A web page or a CSV can be looked at, and it can be changed like any other
  // text.
  const twoWays = named === 'web' || (named === 'grid' && isWritten(node.name));

  const { items: happened, loading: looking } = useList('history', stored ? { ref: node.ref, limit: 1000 } : null);
  const versions = useMemo(() => (stored ? versionsOf(happened, (one) => one.said.map(said).join(', ')) : NONE), [happened, stored]);
  const last = versions.length - 1;
  const [rev, setRev] = useState<number | null>(() => Number(query.get('rev')) || null);
  const index = rev === null ? last : versionAt(versions, rev);
  const past = rev !== null && index < last ? versions[index] : undefined;
  const what = named === 'other' && typeof probe.data?.text === 'string' ? 'plain'
    : named === 'web' && written ? 'code'
    // The rows are always those of the newest version.
    : named === 'grid' && twoWays && (written || past) ? 'plain'
    : named;
  const show = (to: number) => { setPlacing(false); setRev(to >= last ? null : (versions[to]?.rev ?? null)); };
  // The address follows, once the hand that drags the history rests.
  useEffect(() => {
    const timer = setTimeout(() => {
      const next = withQuery(query, { rev: past ? String(past.rev) : null });
      if (!looking && next !== `${location.pathname}${location.search}`) replace(next);
    }, 300);
    return () => clearTimeout(timer);
  }, [past?.rev, looking, query]);

  const { items: all } = useList('comments', { ref: node.ref });
  const threads = useMemo(() => all.map((one) => ({ one, place: placeOf(one) })), [all]);
  const [chosen, setChosen] = useState<string | null>(query.get('comment'));
  const [place, setPlace] = useState<Place | null>(null);
  const [placing, setPlacing] = useState(false);
  const [open, setOpen] = useState<boolean | undefined>(query.has('comment') || undefined);
  const composer = useRef<ComposeHandle>(null);
  /** A spot belongs to the picture as it was then. */
  const versionOf = (thread: Thread) => (thread.rev === null ? last : versionAt(versions, thread.rev));
  const choose = (id: string | null) => {
    setChosen(id);
    const found = threads.find(({ one }) => one.id === id);
    if (found?.place && 'x' in found.place) show(versionOf(found.one));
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
  const folder = holder ? node.ref.slice(0, node.ref.lastIndexOf('/')) : (node.above.at(-1)?.ref ?? null);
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
    replace(holder ? address(holder, { at: partOf(next.ref) }) : address(next));
  };

  const [saving, setSaving] = useState<Saving>('saved');
  const [editor, setEditor] = useState<Editor | null>(null);
  const bringBack = async () => {
    if (!past) return;
    const { blob, text } = await client.ask('read', { ref: node.ref, rev: past.rev });
    const it = act('write', { ref: node.ref, ...(blob ? { blob: blob.id } : { text }) });
    setRev(null);
    say(`${node.name.length > 50 ? 'The file' : node.name} is back to ${moment(past.at)}`, it.undo);
  };

  const nothing = (why: string) => (
    <Nothing icon={ICONS[what]} title={why || (past ? 'No preview of an earlier version' : 'No preview for this kind of file yet')} act={{ label: 'Download', icon: Download, does: () => download(client.wire.address({ ref: node.ref, rev: past?.rev }, { download: true }), node.name) }}>
      It opens in whatever {device.name} uses for it.
    </Nothing>
  );
  const src = client.wire.address({ ref: node.ref, rev: past?.rev ?? versions.at(-1)?.rev });
  const words = (as: 'page' | 'code' | 'plain') => <Words key={node.ref} node={node} what={as} can={can} past={past} before={past && versions[index - 1]} onSaving={setSaving} onEditor={setEditor} />;
  const body = what === 'picture' ? (looking && stored ? <Loading /> : (
      <Picture
        src={src} name={node.name} grow={node.ref} pins={pins} chosen={chosen} onChoose={(id) => choose(chosen === id ? null : id)}
        placing={placing} draft={place && 'x' in place ? place : null} onPlace={write}
        {...(!past && { before, after, onStep: step })}
      />
    ))
    : isText(what) ? words(what)
    : named === 'other' && probe.loading ? <Loading />
    : what === 'video' || what === 'sound' ? <Player src={src} name={node.name} sound={what === 'sound'} />
    : what === 'web' || (what === 'pdf' && roomy) ? <Boxed key={src} src={src} name={node.name} as={what} />
    : what === 'archive' && !past ? <Inside holder={holder ?? node} folder={`${node.ref}/inside`} not={nothing} />
    : what === 'font' ? <Font key={src} src={src} name={node.name} not={nothing} />
    : what === 'grid' && !past ? <Grid node={node} not={(why) => (twoWays ? words('plain') : nothing(why))} />
    // Phones show the first page of a PDF, or nothing. Its text is better. The
    // text is always that of the newest version.
    : (what === 'reading' || what === 'pdf') && !past ? <Reading node={node} not={nothing} />
    : nothing('');

  return (
    <NodeScreen
      node={holder ?? node} {...(at && { at })} room={what === 'page' || what === 'reading' || (what === 'pdf' && !roomy) ? 'reading' : what === 'picture' || what === 'code' || what === 'plain' || what === 'video' || what === 'web' || what === 'pdf' || what === 'grid' ? 'full' : 'normal'}
      {...(what === 'picture' && spot >= 0 && pictures.length > 1 && { tools: <Steps at={spot} of={beside.more ? undefined : pictures.length} what="picture" onStep={step} /> })}
      {...(twoWays && !past && { tools: <Act quiet do={written ? { label: named === 'web' ? 'Show the page' : 'Show the table', icon: named === 'web' ? Globe : Table, does: () => setWritten(false) } : { label: 'Show how it is written', icon: Code, does: () => setWritten(true) }} /> })}
      foot={(versions.length > 0 || editor) && (
        <>
          {editor && !past && <Canvas reason="The buttons of the editor" label="Looks"><EditorBar editor={editor} /></Canvas>}
          {versions.length > 0 && (
            <History
              versions={versions} at={index} onAt={show} onBring={bringBack} not={can ? undefined : 'Needs Write'} offline={!online}
              {...(saving !== 'saved' && !past && { end: <Status live={saving === 'stuck' ? { tone: 'trouble', text: 'Not saved' } : !online ? { tone: 'attention', text: 'Waiting to send' } : { tone: 'quiet', text: 'Saving' }} /> })}
            />
          )}
        </>
      )}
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
