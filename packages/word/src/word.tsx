/// <reference path="./virtual.d.ts" />
// A Word file, on its pages, to read and to change. The file itself is opened in
// a frame that can reach nothing. This holds the frame, hands it what it asks
// for, and draws the bar.

import { Loading } from '@node-black/ui';
import { type Ref, useEffect, useImperativeHandle, useMemo, useRef, useState } from 'react';
import { assets, script } from 'virtual:word-frame';
import { WordBar } from './bar.tsx';
import type { Command, FromFrame, Now, Refused, Style, ToFrame } from './line.ts';
import './word.css';

export interface WordHandle {
  /** The file with everything that was changed. `at` is how many changes are in
   * it. Null if there are no more than `had`: the last letters may not have been
   * told yet, so only this knows for sure. */
  save(had: number): Promise<Saved | null>;
  /** For whoever takes this off the page: saves once more, and only then lets go
   * of the frame. Call it before it is gone. Nothing where a browser cannot
   * move a frame without starting it over. */
  leave(had: number): Promise<Saved | null> | undefined;
}

export interface Saved {
  bytes: ArrayBuffer;
  at: number;
}

export interface WordProps {
  /** What it is called, for people who cannot see it. */
  label: string;
  /** The file. Other bytes open another one. */
  bytes: ArrayBuffer;
  /** Only for reading. */
  locked: boolean;
  /** The pages are there. `losses` is what saving would lose, in words, and
   * `tracks` whether Word would mark every change in it. */
  onOpened?: (losses: string[], tracks: boolean) => void;
  onRefused?: (why: Refused) => void;
  /** Somebody changed something. `at` counts the changes. */
  onChange?: (at: number) => void;
  /** They pressed the keys for saving or for finding something. */
  onKey?: (key: 'save' | 'find') => void;
  ref?: Ref<WordHandle>;
}

/** The page in the frame. It loads its one script and nothing else, and even
 * that script cannot ask for anything. */
export function pageOf(from: string): string {
  const policy = `default-src 'none'; script-src ${from} 'wasm-unsafe-eval'; style-src 'unsafe-inline'; img-src data: blob:; font-src data: blob:; form-action 'none'; base-uri 'none'`;
  return `<!doctype html><html><head><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="${policy}"><meta name="referrer" content="no-referrer"><title>Word</title></head><body><script src="${from}"></script></body></html>`;
}

export function Word({ label, bytes, locked, ref, ...tells }: WordProps) {
  const frame = useRef<HTMLIFrameElement>(null);
  const line = useRef<MessagePort | null>(null);
  const saves = useRef(new Map<number, { done: (it: Saved | null) => void; fail: (e: Error) => void }>());
  const last = useRef(0);
  const leaving = useRef(false);
  const now = useRef({ ...tells, bytes, locked });
  now.current = { ...tells, bytes, locked };
  const [there, setThere] = useState(false);
  const [open, setOpen] = useState(false);
  const [styles, setStyles] = useState<Style[]>([]);
  const [here, setHere] = useState<Now | null>(null);
  const page = useMemo(() => pageOf(new URL(script, location.href).href), []);

  const say = (message: ToFrame, moves: Transferable[] = []) => line.current?.postMessage(message, moves);
  const run = (command: Command) => {
    frame.current?.focus();
    say({ say: 'run', command });
  };

  useEffect(() => {
    const hear = (message: FromFrame) => {
      switch (message.say) {
        case 'ready': return setThere(true);
        case 'opened':
          setStyles(message.styles);
          setOpen(true);
          return now.current.onOpened?.(message.losses, message.tracks);
        case 'refused': return now.current.onRefused?.(message.why);
        case 'now': return setHere(message.now);
        case 'changed': return now.current.onChange?.(message.at);
        case 'key': return now.current.onKey?.(message.key);
        case 'saved':
        case 'not-saved': {
          const one = saves.current.get(message.id);
          saves.current.delete(message.id);
          if (message.say === 'saved') one?.done(message.bytes && { bytes: message.bytes, at: message.at });
          else one?.fail(new Error(message.why));
          return;
        }
        case 'asset': {
          // Only what is on our own list. The frame cannot name an address.
          const { name } = message;
          const from = Object.hasOwn(assets, name) ? assets[name] : undefined;
          const got = from ? fetch(from).then((it) => (it.ok ? it.arrayBuffer() : null), () => null) : Promise.resolve(null);
          void got.then((data) => say({ say: 'asset', name, bytes: data }, data ? [data] : []));
        }
      }
    };
    const begin = (event: MessageEvent) => {
      if (event.source !== frame.current?.contentWindow || event.data !== 'word-frame') return;
      line.current?.close();
      const { port1, port2 } = new MessageChannel();
      port1.onmessage = ({ data }: MessageEvent<FromFrame>) => hear(data);
      line.current = port1;
      // The frame has no origin to name. It is this one window all the same.
      frame.current?.contentWindow?.postMessage('line', '*', [port2]);
    };
    addEventListener('message', begin);
    const open = saves.current;
    return () => {
      removeEventListener('message', begin);
      if (leaving.current) return;
      line.current?.close();
      line.current = null;
      for (const one of open.values()) one.fail(new Error('It was closed'));
      open.clear();
    };
  }, []);

  useEffect(() => {
    if (!there) return;
    setOpen(false);
    setHere(null);
    // A copy goes over, so whoever gave the bytes still has them.
    const copy = bytes.slice(0);
    say({ say: 'open', bytes: copy, locked: now.current.locked }, [copy]);
  }, [there, bytes]);
  useEffect(() => { if (open) say({ say: 'lock', locked }); }, [open, locked]);

  useImperativeHandle(ref, () => {
    const save = (had: number) => new Promise<Saved | null>((done, fail) => {
      if (!line.current) return fail(new Error('It is not open'));
      const id = (last.current += 1);
      saves.current.set(id, { done, fail });
      say({ say: 'save', id, had });
    });
    return {
      save,
      leave(had) {
        const [one, port] = [frame.current, line.current];
        if (!one || !port || !('moveBefore' in document.body)) return undefined;
        const aside = document.createElement('div');
        aside.className = 'wd-aside';
        document.body.append(aside);
        aside.moveBefore(one, null);
        leaving.current = true;
        return save(had).finally(() => {
          port.close();
          aside.remove();
        });
      },
    };
  }, []);

  return (
    <div className="wd">
      {!locked && here && <WordBar now={here} styles={styles} run={run} />}
      <div className="wd-page">
        {!open && <div className="wd-wait"><Loading /></div>}
        <iframe ref={frame} title={label} srcDoc={page} sandbox="allow-scripts" referrerPolicy="no-referrer" data-open={open || undefined} />
      </div>
    </div>
  );
}
