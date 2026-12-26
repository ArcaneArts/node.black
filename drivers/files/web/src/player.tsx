// A film or a sound. The browser brings the controls. If it does not know the
// format, the page says which one that is and where it plays, and the server makes
// a copy if a program for that is installed there.

import { download } from '@node-black/app';
import { type Entry, useAsk, useClient, useGoing } from '@node-black/client';
import { Canvas, Loading, Nothing, Status } from '@node-black/ui';
import { Clapperboard, Download, FileAudio, FileVideo } from 'lucide-react';
import { type CSSProperties, useEffect, useRef, useState } from 'react';
import './player.css';
import './whole.css';
import { aboutOf, codecOf } from './plays.ts';

/** Says when a film or a sound turns out not to play here, and what shape a film
 * has. The browser can know that before anybody listens, because a page is put
 * together some moments before it is shown. So it is also asked. */
export function usePlaying(src: string, cannot: () => void, shape?: (ratio: number) => void) {
  const it = useRef<HTMLVideoElement & HTMLAudioElement>(null);
  const look = () => {
    const el: HTMLMediaElement | null = it.current;
    if (!el) return;
    const [w, h] = el instanceof HTMLVideoElement ? [el.videoWidth, el.videoHeight] : [1, 1];
    // Some play the sound of a film whose picture they do not know.
    if (el.error || (el.readyState >= el.HAVE_CURRENT_DATA && w === 0)) cannot();
    else if (w && h) shape?.(w / h);
  };
  useEffect(look, [src]);
  // A film that is not on the page any more would go on loading, and keep what it has.
  const had = useRef<string | null>(null);
  useEffect(() => {
    const el = it.current;
    if (el && had.current && !el.hasAttribute('src')) el.setAttribute('src', had.current);
    return () => {
      if (!el) return;
      had.current = el.getAttribute('src');
      el.pause();
      el.removeAttribute('src');
      el.load();
    };
  }, [src]);
  return { ref: it, onError: look, onLoadedMetadata: look, onLoadedData: look };
}

export function Player({ src, name, sound, node, starts = false, onMedia }: {
  src: string;
  name: string;
  sound: boolean;
  /** To say more and to have a copy made. Left out for an earlier version, which
   * the server makes nothing of. */
  node?: Entry | undefined;
  /** It begins by itself, if the browser lets it. */
  starts?: boolean;
  /** For controls that are somewhere else. Null once it is gone. */
  onMedia?: (it: HTMLMediaElement | null) => void;
}) {
  const { online } = useGoing();
  const [silent, setSilent] = useState<string | null>(null);
  /** The address of a copy that plays here. */
  const [copy, setCopy] = useState<{ of: string; src: string } | null>(null);
  const shown = copy?.of === src ? copy.src : src;
  const [ratio, setRatio] = useState(16 / 9);
  // Without a connection nothing plays, and that is not the browser's fault.
  const playing = usePlaying(shown, () => { if (online) setSilent(src); }, setRatio);
  const unplayed = silent === src && shown === src;
  useEffect(() => {
    onMedia?.(playing.ref.current);
    return () => onMedia?.(null);
  }, [shown, unplayed]);
  if (unplayed) return <Unplayed name={name} sound={sound} node={node} onCopy={(to) => setCopy({ of: src, src: to })} />;
  return (
    <Canvas reason="The browser plays these itself" label={name} tall={!sound}>
      {sound ? <audio key={shown} {...playing} src={shown} autoPlay={starts} controls style={{ width: '100%' }} /> : (
        <div className="ply fil-whole" style={{ '--ratio': ratio } as CSSProperties}>
          <video key={shown} {...playing} src={shown} autoPlay={starts} controls playsInline />
        </div>
      )}
    </Canvas>
  );
}

function Unplayed({ name, sound, node, onCopy }: { name: string; sound: boolean; node: Entry | undefined; onCopy: (src: string) => void }) {
  const client = useClient();
  const { data, error } = useAsk('read', node ? { ref: `${node.ref}/about.json` } : null);
  const [wants, setWants] = useState(false);
  const about = aboutOf(data?.text);
  if (node && !data && !error) return <Loading />;
  const codec = codecOf(name, sound, about);
  if (node && wants) return <Making node={node} sound={sound} codec={codec.name} onCopy={onCopy} />;
  // Nothing is made of an earlier version, and nothing is made without ffmpeg.
  const act = node && (about?.copies ? { label: 'Make a copy that plays here', icon: Clapperboard, does: () => setWants(true) } : { label: 'Download', icon: Download, does: () => download(client.wire.address({ ref: node.ref }, { download: true }), name) });
  return (
    <Nothing icon={sound ? FileAudio : FileVideo} title={`This browser does not play ${codec.name}`} {...(act && { act })}>
      {codec.where} {about?.copies ? 'The file itself stays as it is.' : 'Downloaded, it opens in whatever this device uses for it.'}
    </Nothing>
  );
}

/** How often to ask how far it is. If nobody asks for a minute, the server
 * stops. */
const EVERY = 1500;

function Making({ node, sound, codec, onCopy }: { node: Entry; sound: boolean; codec: string; onCopy: (src: string) => void }) {
  const client = useClient();
  const [state, setState] = useState<{ state: string; done?: number | null; why?: string } | null>(null);
  useEffect(() => {
    const stop = new AbortController();
    let timer: ReturnType<typeof setTimeout> | undefined;
    const look = async () => {
      try {
        const { text } = await client.wire.run('read', { ref: `${node.ref}/plays.json` }, { signal: stop.signal });
        const now = JSON.parse(text ?? 'null') as { state: string; done?: number | null; why?: string };
        if (stop.signal.aborted) return;
        if (now.state === 'ready') return onCopy(client.wire.address({ ref: `${node.ref}/plays.${sound ? 'm4a' : 'mp4'}` }));
        setState(now);
        if (now.state === 'failed') return;
      } catch (e) {
        if (stop.signal.aborted) return;
        if (!(e instanceof Error && e.name === 'Unreachable')) return setState({ state: 'failed' });
      }
      timer = setTimeout(() => void look(), EVERY);
    };
    void look();
    return () => {
      stop.abort();
      clearTimeout(timer);
    };
  }, [client, node.ref]);
  if (state?.state === 'failed') {
    return (
      <Nothing icon={sound ? FileAudio : FileVideo} title="No copy could be made of it" act={{ label: 'Download', icon: Download, does: () => download(client.wire.address({ ref: node.ref }, { download: true }), node.name) }}>
        The server could not read this {codec} file. It may be damaged.
      </Nothing>
    );
  }
  const done = state?.done ?? undefined;
  return (
    <Nothing icon={sound ? FileAudio : FileVideo} title="Making a copy that plays here">
      <Status live={{ tone: 'moving', text: done === undefined ? 'Working on it' : `${Math.floor(done * 100)}%`, ...(done !== undefined && { progress: done }) }} /> You can leave and come back within a minute.
    </Nothing>
  );
}
