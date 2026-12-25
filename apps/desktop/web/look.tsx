// The first start with made-up answers, for pictures and checks. Never part of an app.
//   look.html?at=where       the page for the address. What is typed decides what comes back.
//   look.html?at=keep        what to keep on this computer. Also `keep-many`, `keep-full`, `keep-away`,
//                            and `keep-slow`, where the list comes with `window.arrive()`.

import { Text, Ui } from '@node-black/ui';
import { StrictMode, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { type Choice, KeepHere, type Keeps } from './first/keep.tsx';
import { type Answer, type Finds, Where } from './first/where.tsx';

const at = new URLSearchParams(location.search).get('at') ?? 'where';
const did: unknown[] = [];
let looks = 0;
let arrive = () => {};
const arrived = new Promise<void>((done) => { arrive = done; });
Object.assign(window, { did, arrive });
const GB = 1e9;

const finds: Finds = {
  find: async (text) => {
    did.push(['find', text]);
    const address = `https://${text.replace(/^https?:\/\//, '').split('/')[0]}`;
    const answers: Record<string, Answer> = {
      'gone.example.org': { is: 'nobody', address },
      'news.example.org': { is: 'other', address },
      'old.example.org': { is: 'server_old', address },
      'new.example.org': { is: 'app_old', address },
      '192.168.1.20:4747': { is: 'found', address: `http://${text}`, name: null, safe: false, invite: null, code: null },
      hello: { is: 'no_address' },
    };
    if (!navigator.onLine) return { is: 'nobody', address };
    return answers[text] ?? { is: 'found', address, name: 'Tidewater', safe: true, invite: text.split('/invite/')[1] ?? null, code: null };
  },
  belong: async ({ address }) => void did.push(['belong', address]),
};

const own: Choice = { ref: 'node:sam', name: 'sam', bytes: 2.1 * GB, mine: true };
const some: Choice[] = [own, { ref: 'node:projects', name: 'projects', bytes: 38 * GB, mine: false }, { ref: 'node:photos', name: 'photos', bytes: 214 * GB, mine: false }, { ref: 'node:legal', name: 'legal', bytes: null, mine: false }];
const many: Choice[] = [own, ...Array.from({ length: 24 }, (_, i): Choice => ({ ref: `node:n${i}`, name: i === 0 ? 'a name that somebody made far too long because nobody ever told them to stop '.repeat(3).trim() : `folder ${i}`, bytes: i * GB, mine: false }))];
const keeps: Keeps = {
  look: async () => {
    // The second time it is there again.
    if (at === 'keep-away' && (looks += 1) < (import.meta.env.DEV ? 3 : 2)) throw new Error('nobody answers');
    if (at === 'keep-slow') await arrived;
    return { choices: at === 'keep-many' ? many : some, free: at === 'keep-full' ? 12 * GB : 312 * GB };
  },
  done: async (refs, starts) => void did.push(['done', refs, starts]),
  bring: async () => { did.push(['bring']); return 'Harbor photos'; },
};

function Look() {
  const [next, setNext] = useState(false);
  if (next) return <Text>And on it goes.</Text>;
  return at.startsWith('keep') ? <KeepHere device="this Mac" keeps={keeps} onDone={() => setNext(true)} />
    : <Where app="node.black" device="this Mac" finds={finds} onFound={(found) => { did.push(['found', found.invite]); setNext(true); }} />;
}

const root = document.getElementById('root');
if (root) {
  createRoot(root).render(
    <StrictMode>
      <Ui host={{ go: () => {}, href: (to) => to, me: '', now: Date.now, device: 'this Mac', person: (id) => ({ id, name: id, is: 'person' }) }}><Look /></Ui>
    </StrictMode>,
  );
}
