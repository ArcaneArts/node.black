import '../../ui/src/base.css';
import './bench.css';
import { StrictMode, useEffect, useMemo, useRef, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { Compare, type Editor, EditorBar, TextEditor } from '../src/index.ts';
import { writing, type WritingHandle } from '../src/small.tsx';
import { type Case, CASES } from './cases.ts';
import { add, find, NODES, opened, picture } from './world.ts';

function Card({ address, words }: { address: string; words: string }) {
  const node = NODES.find((one) => one.address === address);
  if (address === 'node:ph0to') return <img src={picture(address) ?? ''} alt={words} />;
  return (
    <span className="bench-card">
      <b>{node?.name ?? words}</b>
      <small>{node?.about ?? 'You cannot open this'}</small>
    </span>
  );
}

const said: unknown[] = [];
Object.assign(window, { opened, said });

function Page({ one }: { one: Extract<Case, { is: 'page' }> }) {
  const [editor, setEditor] = useState<Editor | null>(null);
  const show = useMemo(() => ({ kind: 'page' as const, hint: 'Write, or press / to put something in', covered: { top: 56 }, find, add, picture, open: (to: unknown) => void opened.push(to) }), []);
  if (editor) Object.assign(window, { editor });
  return (
    <div className="bench-page">
      <div className="bench-top">{editor && <EditorBar editor={editor} />}</div>
      <TextEditor id={one.id} file={one.text} locked={one.locked ?? false} show={show} Card={Card} onReady={setEditor} />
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

/** Stands in for the bar of the component library, which draws the frame. */
function Bar({ label, enter, onSay }: { label: string; enter: 'sends' | 'breaks'; onSay: (text: string) => void }) {
  const text = useRef('');
  const place = useRef<WritingHandle>(null);
  return (
    <div className="bench-bar">
      <Writing
        ref={place}
        label={label}
        start=""
        enter={enter}
        suggest={suggest}
        onText={(now) => {
          text.current = now;
          Object.assign(window, { written: now });
        }}
        onSend={() => {
          if (!text.current.trim()) return;
          onSay(text.current.trim());
          place.current?.clear();
        }}
        onUp={() => void said.push('up')}
        onFiles={(files) => void said.push(...files.map((file) => file.name))}
      />
    </div>
  );
}

function Small({ one }: { one: Extract<Case, { is: 'small' }> }) {
  const [all, setAll] = useState(one.said);
  const say = (text: string) => setAll((now) => [...now, { who: 'Sam', text }]);
  return (
    <div className="bench-chat">
      {all.map(({ who, text }, i) => <article key={i}><b>{who}</b><Said text={text} /></article>)}
      <Bar label="Message #harbor" enter="sends" onSay={say} />
      <Bar label="Write a longer comment" enter="breaks" onSay={say} />
    </div>
  );
}

function Shown({ one }: { one: Case }) {
  if (one.is === 'page') return <Page one={one} />;
  if (one.is === 'small') return <Small one={one} />;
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
