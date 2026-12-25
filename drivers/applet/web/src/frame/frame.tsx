// The locked frame an app is drawn in. It is a page with an origin of its own,
// without cookies, and its policy lets it load and send nothing at all. In here
// are this code, which is ours, and a worker with the code of the app.
//
// It has two lines: one to the worker and one to the page around it. Neither
// side trusts it with anything. The page checks every request by itself.

import { type Host, Loading, say, Strip, type Theme, Ui } from '@node-black/ui';
import { useEffect, useMemo, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { NAMES } from '../kit/parts.ts';
import type { Person } from '../kit/kit.ts';
import type { FromWorker, ToWorker } from '../kit/worker.ts';
import { Drawn, type Press } from './draw.tsx';
import './frame.css';

/** The kit for the worker, put in here as text when the frame is built. */
declare const __KIT__: string;

/** What the page says to the frame. */
export type ToFrame =
  | { t: 'open'; code: string; people: readonly Person[]; avatars: readonly string[]; me: string; theme: Theme; device: string }
  | { t: 'theme'; theme: Theme }
  | { t: 'answer'; id: number; answer: { ok?: unknown; error?: string } };
/** What the frame says to the page. `open` is sent once, to get the line. */
export type FromFrame = Exclude<FromWorker, { t: 'tree' } | { t: 'pressed' } | { t: 'say' }>;

type Open = Extract<ToFrame, { t: 'open' }>;

/** The worker's own text. The app begins on the line after the first. */
function sourceOf(code: string): string {
  const before = `${__KIT__}\nkit.run(function ($h, ${NAMES.join(', ')}) { 'use strict';\n`;
  return `${before}${code}\n}, ${before.split('\n').length});`;
}

function App({ open, theme, port }: { open: Open; theme: Theme; port: MessagePort }) {
  const [tree, setTree] = useState<unknown>(null);
  const [broken, setBroken] = useState<string | null>(null);
  const press = useMemo(() => ({ now: (async () => undefined) as Press }), []);

  useEffect(() => {
    const address = URL.createObjectURL(new Blob([sourceOf(open.code)], { type: 'text/javascript' }));
    const worker = new Worker(address);
    const send = (it: ToWorker) => worker.postMessage(it);
    const waits = new Map<number, (gave: Readonly<Record<string, string>> | undefined) => void>();
    let next = 0;
    press.now = (fn, given) => new Promise((done) => {
      const id = next++;
      waits.set(id, done);
      send({ t: 'press', fn, given, id });
    });
    const broke = (why: string) => {
      setBroken(why);
      port.postMessage({ t: 'broke', why } satisfies FromFrame);
      waits.forEach((done) => done(undefined));
      waits.clear();
    };
    worker.onmessage = ({ data }: MessageEvent<FromWorker>) => {
      switch (data.t) {
        case 'tree': setTree(data.tree); break;
        case 'pressed': {
          const { gave } = data as { gave: unknown };
          const wrong = typeof gave === 'object' && gave !== null ? Object.fromEntries(Object.entries(gave).filter((one): one is [string, string] => typeof one[1] === 'string')) : {};
          waits.get(data.id)?.(Object.keys(wrong).length > 0 ? wrong : undefined);
          waits.delete(data.id);
          break;
        }
        case 'say': say(String(data.text).slice(0, 300)); break;
        case 'broke': broke(String(data.why).slice(0, 1000)); break;
        case 'look': case 'forget': case 'act': port.postMessage(data); break;
        default:
      }
    };
    worker.onerror = (e) => { e.preventDefault(); broke(e.message || 'The app could not start.'); };
    port.onmessage = ({ data }: MessageEvent<ToFrame>) => {
      if (data.t === 'answer') send({ t: 'answer', id: data.id, answer: data.answer });
      else if (data.t === 'theme') dispatchEvent(new CustomEvent('theme', { detail: data.theme }));
    };
    send({ t: 'begin', people: open.people, me: open.me });
    return () => {
      worker.terminate();
      URL.revokeObjectURL(address);
    };
  }, [open, port]);

  const ids = useMemo(() => open.people.map((one) => one.id), [open]);
  const host = useMemo((): Host => {
    const people = new Map(open.people.map((one) => [one.id, one]));
    const avatars = new Set(open.avatars);
    return {
      now: Date.now, go: () => {}, href: () => '', me: open.me, device: open.device,
      person: (id) => ({ id, name: people.get(id)?.name ?? 'Somebody', is: avatars.has(id) ? 'avatar' : people.has(id) ? 'person' : 'stranger' }),
    } as Host;
  }, [open]);
  return (
    <Ui host={host} theme={theme}>
      <main className="app-page">
        {broken !== null && <Strip tone="trouble" title="This app has a mistake in it.">{broken}</Strip>}
        {tree === null ? broken === null && <Loading /> : <Drawn tree={tree} press={(fn, given) => press.now(fn, given)} people={ids} />}
      </main>
    </Ui>
  );
}

function Frame({ open, port }: { open: Open; port: MessagePort }) {
  const [theme, setTheme] = useState(open.theme);
  useEffect(() => {
    const hear = (e: Event) => setTheme((e as CustomEvent<Theme>).detail);
    addEventListener('theme', hear);
    return () => removeEventListener('theme', hear);
  }, []);
  return <App open={open} theme={theme} port={port} />;
}

// The page around it gives us one line, right after we say that we are here.
// Nobody else is listened to, and nothing is said to anybody else.
addEventListener('message', function first(e: MessageEvent<ToFrame>) {
  const [port] = e.ports;
  if (e.source !== parent || e.data?.t !== 'open' || !port) return;
  removeEventListener('message', first);
  createRoot(document.getElementById('root')!).render(<Frame open={e.data} port={port} />);
});
parent.postMessage({ t: 'here' }, '*');
