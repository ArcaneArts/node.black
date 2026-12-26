// A file in a quick look: the same viewers as on its page, as large as there is
// room. Text can be changed right there. Versions, comments and spots in a picture
// are on the page.

import { download, type KindQuick, later, TextQuick, useKinds, useLooked } from '@node-black/app';
import { type Entry, nodeOf, partOf, refOf, useAsk, useClient, useNode } from '@node-black/client';
import { Act, Canvas, Loading, Nothing, Picture, QuickPage, Text } from '@node-black/ui';
import { Download, FileAudio, Pause, Play, Volume2, VolumeX } from 'lucide-react';
import { type ReactNode, useEffect, useState } from 'react';
import { Boxed } from './boxed.tsx';
import { Font } from './font.tsx';
import { Grid } from './grid.tsx';
import { ICONS } from './icons.ts';
import { isLog } from './log/said.ts';
import { Player } from './player.tsx';
import { Reading, whyNot } from './reading.tsx';
import { VIEWERS } from './viewers.tsx';
import { cannotDraw, draws, isText, type What, whatIs, writtenAs } from './what.ts';

const Pages = later(() => import('./pages.tsx'));
/** As on the page: a longer one is only read. */
const MOST = 1_500_000;
/** The server takes these apart below the file. */
const APART = /\.eml$/i;

export default function FileQuick({ node }: KindQuick) {
  const { viewerOf } = useKinds();
  useLooked(node.ref);
  const named = whatIs(node.name);
  const drawn = viewerOf(node.name) !== undefined;
  const short = (node.bytes ?? Infinity) < 400_000;
  // The name says nothing, so the server is asked if it is text, or a log.
  const unsure = !drawn && (named === 'other' || /\.(?:txt|text)$/i.test(node.name));
  const { data, loading } = useAsk('read', unsure ? { ref: node.ref, ...(!short && { to: 16_000 }) } : null);
  // Decided once, or it would change while somebody types.
  const [log, setLog] = useState<boolean | null>(null);
  if (log === null && typeof data?.text === 'string') setLog(isLog(data.text));
  if (unsure && loading) return <QuickPage><Loading as="page" /></QuickPage>;
  const what: What = log ? 'log' : named === 'rich' && (node.bytes ?? 0) > MOST ? 'reading' : named === 'other' && short && typeof data?.text === 'string' ? 'plain' : named;
  if (drawn) return <Drawn node={node} />;
  if (isText(what)) return <TextQuick node={node} what={what} />;
  return <Shown node={node} what={what} />;
}

/** What to show for something that cannot be shown. */
function useNothing(node: Entry, what: What): (why: string) => ReactNode {
  const client = useClient();
  return (why) => (
    <Nothing icon={ICONS[what]} title={why || 'No preview for this kind of file yet'} act={{ label: 'Download', icon: Download, does: () => download(client.wire.address({ ref: node.ref }, { download: true }), node.name) }}>
      It opens in whatever this device uses for it.
    </Nothing>
  );
}

/** Another driver knows it better, such as the calendar an `.ics`. */
function Drawn({ node }: { node: Entry }) {
  const nothing = useNothing(node, whatIs(node.name));
  const { viewerOf } = useKinds();
  const Own = viewerOf(node.name);
  const apart = APART.test(node.name);
  const { data, error } = useAsk('read', apart ? null : { ref: node.ref });
  if (!Own) return null;
  return <QuickPage>{error ? nothing(whyNot(error)) : !apart && !data ? <Loading /> : !apart && data?.text === null ? nothing('This is too long to show here.') : <Own node={node} text={data?.text ?? ''} />}</QuickPage>;
}

function Shown({ node, what }: { node: Entry; what: What }) {
  const client = useClient();
  const nothing = useNothing(node, what);
  const src = client.wire.address({ ref: node.ref, rev: node.rev ?? undefined });
  const viewer = VIEWERS[what];
  switch (what) {
    case 'picture':
      return <QuickPage room="full"><Drawing node={node} src={src} /></QuickPage>;
    case 'video': case 'sound':
      return <Playing node={node} src={src} sound={what === 'sound'} />;
    // Not in the viewer of the browser, which would keep every key for itself.
    case 'pdf':
      return <QuickPage room="under"><Pages src={src} name={node.name} not={nothing} /></QuickPage>;
    case 'web':
      return <QuickPage room="full"><Boxed src={src} name={node.name} as="web" /></QuickPage>;
    case 'grid':
      return <Rows node={node} not={nothing} />;
    case 'reading':
      return <QuickPage room="reading"><Reading node={node} found={null} not={nothing} /></QuickPage>;
    case 'font':
      return <QuickPage><Font src={src} name={node.name} not={nothing} /></QuickPage>;
    default:
      return viewer ? <QuickPage room={viewer.full ? 'full' : 'normal'}><Viewed node={node} what={what} not={nothing} /></QuickPage> : <QuickPage>{nothing('')}</QuickPage>;
  }
}

/** An empty CSV has no rows, and is text to write in. */
function Rows({ node, not }: { node: Entry; not: (why: string) => ReactNode }) {
  const [asText, setAsText] = useState(false);
  if (asText) return <TextQuick node={node} what="plain" />;
  return <QuickPage room="full"><Grid node={node} not={(why) => (writtenAs(node.name) ? <Instead does={() => setAsText(true)} /> : not(why))} /></QuickPage>;
}
function Instead({ does }: { does: () => void }) {
  useEffect(does, []);
  return <Loading />;
}

/** What is stored may be an archive with this in it. */
function Viewed({ node, what, not }: { node: Entry; what: What; not: (why: string) => ReactNode }) {
  const inside = partOf(node.ref).kind === 'path';
  const { data: holder } = useNode(inside ? refOf(nodeOf(node.ref)) : null);
  const viewer = VIEWERS[what];
  if (!viewer || (inside && !holder)) return <Loading />;
  return <viewer.Show node={node} holder={holder ?? node} past={undefined} not={not} />;
}

function Drawing({ node, src }: { node: Entry; src: string }) {
  const client = useClient();
  const [, setTried] = useState(0);
  const copy = client.wire.address({ ref: `${node.ref}/preview.jpg` });
  const can = draws(node.name);
  return <Picture src={can === false ? copy : src} name={node.name} {...(can === undefined && { instead: copy, onInstead: () => { cannotDraw(node.name); setTried((n) => n + 1); } })} />;
}

const clock = (seconds: number) => `${Math.floor(seconds / 60)}:${String(Math.floor(seconds % 60)).padStart(2, '0')}`;

/** A film or a sound begins by itself, as on a Mac, and ends when somebody goes on. */
function Playing({ node, src, sound }: { node: Entry; src: string; sound: boolean }) {
  const [it, setIt] = useState<HTMLMediaElement | null>(null);
  const [, again] = useState(0);
  useEffect(() => {
    if (!it) return;
    const tell = () => again((n) => n + 1);
    const all = ['play', 'pause', 'timeupdate', 'volumechange', 'loadedmetadata', 'ended'] as const;
    for (const one of all) it.addEventListener(one, tell);
    tell();
    return () => { for (const one of all) it.removeEventListener(one, tell); };
  }, [it]);
  const player = <Player src={src} name={node.name} sound={sound} node={node} starts onMedia={setIt} />;
  const known = it !== null && Number.isFinite(it.duration) && it.duration > 0;
  return (
    <QuickPage
      room={sound ? 'normal' : 'full'}
      tools={known && (
        <>
          <Act quiet do={it.paused ? { label: 'Play', icon: Play, does: () => void it.play().catch(() => {}) } : { label: 'Pause', icon: Pause, does: () => it.pause() }} />
          <Text quiet small>{clock(it.currentTime)} of {clock(it.duration)}</Text>
          <Act quiet do={{ label: it.muted ? 'Sound on' : 'Sound off', icon: it.muted ? VolumeX : Volume2, does: () => { it.muted = !it.muted; } }} />
        </>
      )}
    >
      {!sound ? player : <Canvas reason="A sound, with its mark above it" label={node.name}><div className="ply-hear">{it && <FileAudio size={88} strokeWidth={1} aria-hidden />}{player}</div></Canvas>}
    </QuickPage>
  );
}
