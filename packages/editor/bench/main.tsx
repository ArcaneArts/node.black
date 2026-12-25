import '../../ui/src/base.css';
import './bench.css';
import { StrictMode, useEffect, useMemo, useRef, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { Compare, type Editor, EditorBar, PageChanges, type Quote, TextEditor, toPaper } from '../src/index.ts';
import { Compose, type Host, Ui } from '@node-black/ui';
import { writing } from '../src/small.tsx';
import { type Case, CASES } from './cases.ts';
import { add, find, NODES, opened, ours, picture } from './world.ts';

function Card({ address, words }: { address: string; words: string }) {
  const node = NODES.find((one) => one.address === address);
  // A table that comes a moment later and has something to press in it.
  const [late, setLate] = useState(address !== 'node:t4ble');
  const [ticked, setTicked] = useState(false);
  useEffect(() => { const timer = setTimeout(() => setLate(true), 250); return () => clearTimeout(timer); }, []);
  if (address === 'node:t4ble') return <span className="bench-table">{late && <><b data-embed-name="">Tasks</b><label><input type="checkbox" checked={ticked} onChange={() => setTicked(!ticked)} /> Bring in the boats</label></>}</span>;
  if (address === 'node:ph0to') return <img src={picture(address) ?? ''} alt={words} />;
  return (
    <span className="bench-card">
      <b>{node?.name ?? words}</b>
      <small>{node?.about ?? 'You cannot open this'}</small>
    </span>
  );
}

const said: unknown[] = [];
Object.assign(window, { opened, said, toPaper });

function Page({ one }: { one: Extract<Case, { is: 'page' | 'rich' }> }) {
  const [editor, setEditor] = useState<Editor | null>(null);
  const show = useMemo(() => (one.is === 'rich' ? { kind: 'rich' as const, covered: { top: 56 }, open: (to: unknown) => void opened.push(to) } : { kind: 'page' as const, hint: 'Write, or press / to put something in', covered: { top: 56 }, find, ours, add, picture, open: (to: unknown) => void opened.push(to) }), [one]);
  // At once, and not with the next drawing: a check may already ask for it.
  const ready = (now: Editor | null) => { if (now) Object.assign(window, { editor: now }); setEditor(now); };
  return (
    <div className="bench-page">
      <div className="bench-top">{editor && <EditorBar editor={editor} />}</div>
      <TextEditor id={one.id} file={one.text} locked={one.locked ?? false} show={show} Card={Card} onReady={ready} />
    </div>
  );
}

/** Comments on words, kept by the page as a server would. */
function Talked({ one }: { one: Extract<Case, { is: 'talks' }> }) {
  const [talks, setTalks] = useState(() => one.about.map(({ id, who, quote }) => ({ id, who, quote, at: { from: one.text.indexOf(quote), to: one.text.indexOf(quote) + quote.length } })));
  const [chosen, setChosen] = useState<string | null>(null);
  const quoted = (it: Quote) => {
    said.push(it);
    const id = `new-${talks.length}`;
    setTalks([...talks, { id, who: 'Dana', quote: it.quote, at: { from: it.from, to: it.from + it.quote.length } }]);
    setChosen(id);
  };
  const show = useMemo(() => (one.kind === 'page' ? { kind: 'page' as const, find, picture } : { kind: 'code' as const, name: one.file }), [one]);
  Object.assign(window, { choose: setChosen, chosen });
  return (
    <div className={one.kind === 'page' ? 'bench-page bench-roomy' : 'bench-code'}>
      <TextEditor id={one.id} file={one.text} show={show} talks={talks} chosenTalk={chosen} onTalk={setChosen} onQuote={quoted} onReady={(editor) => void (editor && Object.assign(window, { editor }))} />
    </div>
  );
}

function CodeFile({ one }: { one: Extract<Case, { is: 'code' | 'plain' }> }) {
  const ready = (editor: Editor | null) => {
    if (!editor) return;
    Object.assign(window, { editor });
    if (one.was !== undefined) editor.compareWith(one.was);
    if (one.comments) editor.comments = one.comments;
    if (one.problems) editor.problems = one.problems;
  };
  const talks = one.comments ? { onComment: (id: string) => void said.push(id), onNewComment: (line: number) => void said.push(line) } : {};
  return <div className="bench-code"><TextEditor id={one.id} file={one.text} show={{ kind: one.is, name: one.file, ...talks }} onReady={ready} /></div>;
}

function Two({ one }: { one: Extract<Case, { is: 'compare' }> }) {
  const parent = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!parent.current) return;
    const compare = new Compare({ parent: parent.current, name: one.file, before: one.before, after: one.after, columns: one.columns, onNewComment: (side, line) => void said.push([side, line]) });
    Object.assign(window, { compare });
    return () => compare.destroy();
  }, [one]);
  return <div className="bench-code" ref={parent} />;
}

const { Writing, Said } = writing({ find, picture, Card, open: (to) => void opened.push(to) });
const COMMANDS = ['remind', 'poll', 'away'].map((name) => ({ id: name, name, note: 'Command' }));
const SIGNS = [['\u{1F44D}', 'yes good thumbs'], ['\u{1F602}', 'laugh tears'], ['\u{26F5}', 'boat sail']].map(([sign = '', words = '']) => ({ sign, words }));
const suggest = {
  '@': (typed: string) => NODES.filter((one) => one.person && one.name.toLowerCase().startsWith(typed.toLowerCase())).map(({ address, name, about }) => ({ id: address, name, address, note: about })),
  '/': (typed: string) => COMMANDS.filter((one) => one.name.startsWith(typed)),
  ':': (typed: string) => SIGNS.filter((one) => one.words.split(' ').some((word) => word.startsWith(typed))).map(({ sign, words }) => ({ id: sign, name: `${sign} ${words}`, text: sign })),
};

const host: Host = {
  now: () => Date.UTC(2026, 11, 24, 12),
  timeZone: 'UTC',
  hour12: false,
  go: () => {},
  href: (to) => to,
  person: (id) => ({ id, name: id, is: 'person' }),
  me: 'sam',
  device: 'this computer',
  Writing,
  Said,
};

/** With the real bar of the component library, which has the editor in it. */
function Small({ one }: { one: Extract<Case, { is: 'small' }> }) {
  const [all, setAll] = useState(one.said);
  const say = (text: string) => setAll((now) => [...now, { who: 'Sam', text }]);
  const told = (now: string) => Object.assign(window, { written: now });
  return (
    <Ui host={host}>
      <div className="bench-chat">
        {all.map(({ who, text }, i) => <article key={i}><b>{who}</b><Said text={text} /></article>)}
        <Compose label="Message #harbor" files suggest={suggest} onText={told} onUp={() => void said.push('up')} onSend={(text, files) => void (files.length > 0 ? said.push(...files.map((file) => file.name)) : say(text))} />
        <Compose label="Write a longer comment" enter="breaks" onText={told} onSend={say} />
      </div>
    </Ui>
  );
}

/** Talks to a server through whoever opened this page. */
interface Bridge {
  liveSend: (id: number, text: string) => void;
  liveLeave: (id: number) => void;
  /** One for each connection, as with real ones. */
  liveHears: Record<number, { open: () => void; message: (text: string) => void; close: () => void }>;
}

function Together() {
  const [editor, setEditor] = useState<Editor | null>(null);
  const bridge = window as unknown as Bridge;
  const live = useMemo(() => ({
    connect: (hears: Bridge['liveHears'][number]) => {
      bridge.liveHears ??= {};
      const id = Object.keys(bridge.liveHears).length;
      bridge.liveHears[id] = hears;
      setTimeout(hears.open);
      return { send: (text: string) => bridge.liveSend(id, text), close: () => bridge.liveLeave(id) };
    },
    keep: {
      get: async (key: string) => localStorage.getItem(key),
      set: async (key: string, value: unknown) => localStorage.setItem(key, String(value)),
      remove: async (key: string) => localStorage.removeItem(key),
    },
  }), []);
  // At once, and not with the next drawing: a check may already ask for it.
  const ready = (now: Editor | null) => { if (now) Object.assign(window, { editor: now }); setEditor(now); };
  return (
    <div className="bench-page">
      <div className="bench-top">{editor && <EditorBar editor={editor} />}</div>
      <TextEditor id="live" file="" show={{ kind: 'page', covered: { top: 56 }, find }} live={live} onLive={(now) => Object.assign(window, { live: now })} onReady={ready} />
    </div>
  );
}

function Shown({ one }: { one: Case }) {
  if (one.is === 'page' || one.is === 'rich') return <Page one={one} />;
  if (one.is === 'small') return <Small one={one} />;
  if (one.is === 'live') return <Together />;
  if (one.is === 'talks') return <Talked one={one} />;
  if (one.is === 'changes') return <div className="bench-page"><PageChanges before={one.before} after={one.after} Card={Card} /></div>;
  if (one.is === 'compare') return <Two one={one} />;
  return <CodeFile one={one} />;
}

function Bench() {
  const one = CASES.find(({ id }) => id === location.hash.slice(2));
  if (one) return <Shown one={one} />;
  return <nav className="bench-list">{CASES.map(({ id, name }) => <a key={id} href={`#/${id}`}>{name}</a>)}</nav>;
}

addEventListener('hashchange', () => location.reload());
const root = document.querySelector('#root');
if (root) createRoot(root).render(<StrictMode><Bench /></StrictMode>);
