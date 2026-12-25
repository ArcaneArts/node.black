// A film or a sound. The browser brings the controls. If it does not know the
// format, the page says which one that is and where it plays, and the server makes
// a copy if a program for that is installed there.

import { download } from '@node-black/app';
import { type Entry, useAsk, useClient } from '@node-black/client';
import { Act, Canvas, Loading, Nothing, Status } from '@node-black/ui';
import { Clapperboard, Download, FileAudio, FileVideo } from 'lucide-react';
import { useEffect, useState } from 'react';
import { aboutOf, codecOf } from './plays.ts';

export function Player({ src, name, sound, node }: {
  src: string;
  name: string;
  sound: boolean;
  /** To say more and to have a copy made. Left out for an earlier version, which
   * the server makes nothing of. */
  node?: Entry | undefined;
}) {
  const [silent, setSilent] = useState<string | null>(null);
  /** The address of a copy that plays here. */
  const [copy, setCopy] = useState<{ of: string; src: string } | null>(null);
  const shown = copy?.of === src ? copy.src : src;
  if (silent === src && shown === src) return <Unplayed name={name} sound={sound} node={node} onCopy={(to) => setCopy({ of: src, src: to })} />;
  const cannot = () => setSilent(src);
  return (
    <Canvas reason="The browser plays these itself" label={name} tall={!sound}>
      {sound ? <audio key={shown} src={shown} controls onError={cannot} style={{ width: '100%' }} /> : (
        <video
          key={shown} src={shown} controls playsInline onError={cannot} style={{ width: '100%', height: '100%', borderRadius: 14 }}
          // Some play the sound of a film whose picture they do not know.
          onLoadedData={({ currentTarget: film }) => { if (film.videoWidth === 0) cannot(); }}
        />
      )}
    </Canvas>
  );
}

function Unplayed({ name, sound, node, onCopy }: { name: string; sound: boolean; node: Entry | undefined; onCopy: (src: string) => void }) {
  const client = useClient();
  const { data, error } = useAsk('read', node ? { ref: `${node.ref}/about.json` } : null);
  const [wants, setWants] = useState(false);
  const about = aboutOf(data?.text);
  const save = { label: 'Download', icon: Download, does: () => download(client.wire.address({ ref: node?.ref ?? '' }, { download: true }), name) };
  if (node && !data && !error) return <Loading />;
  const codec = codecOf(name, sound, about);
  const words = `${codec.where} It also opens in whatever this device uses for it.`;
  const title = `This browser does not play ${codec.name}`;
  if (!node) return <Nothing icon={sound ? FileAudio : FileVideo} title={title}>{words}</Nothing>;
  if (wants) return <Making node={node} sound={sound} codec={codec.name} onCopy={onCopy} />;
  return (
    <Nothing icon={sound ? FileAudio : FileVideo} title={title} act={about?.copies ? { label: 'Make a copy that plays here', icon: Clapperboard, does: () => setWants(true) } : save}>
      {words}{about?.copies && <> The file itself stays as it is. <Act plain do={save} /></>}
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
