// The editor by itself, for the checks. `openWord` takes a file.

import { type Host, Ui } from '@node-black/ui';
import { useRef, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { Word, type WordHandle } from '../src/index.ts';

declare global {
  interface Window {
    openWord(bytes: number[], locked?: boolean): Promise<string[]>;
    saveWord(): Promise<{ bytes: number[]; at: number }>;
    changes: number;
  }
}

const host: Host = {
  now: () => Date.UTC(2026, 11, 25, 12), timeZone: 'UTC', hour12: false, go: () => {}, href: (to) => to,
  person: (id) => ({ id, name: id, is: 'person' }), me: 'sam', device: 'this computer',
};

function Bench() {
  const [file, setFile] = useState<{ bytes: ArrayBuffer; locked: boolean } | null>(null);
  const wait = useRef<{ done: (losses: string[]) => void; fail: (e: Error) => void } | null>(null);
  const word = useRef<WordHandle>(null);
  window.openWord = (bytes, locked = false) => new Promise((done, fail) => {
    window.changes = 0;
    wait.current = { done, fail };
    setFile({ bytes: new Uint8Array(bytes).buffer, locked });
  });
  window.saveWord = async () => {
    const it = await word.current?.save(-1);
    if (!it) throw new Error('nothing is open');
    return { bytes: [...new Uint8Array(it.bytes)], at: it.at };
  };
  return (
    <div style={{ height: '100dvh' }}>
      {file && <Word ref={word} label="A file" bytes={file.bytes} locked={file.locked} onOpened={(losses) => wait.current?.done(losses)} onRefused={(why) => wait.current?.fail(new Error(why))} onChange={(at) => { window.changes = at; }} />}
    </div>
  );
}

const root = document.querySelector('#root');
if (root) createRoot(root).render(<Ui host={host}><Bench /></Ui>);
