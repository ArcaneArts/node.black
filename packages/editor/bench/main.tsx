import '../../../drafts/src/shared/theme.css';
import '../src/editor.css';
import './bench.css';
import { StrictMode, useMemo, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { type Editor, EditorBar, TextEditor } from '../src/index.ts';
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

function Shown({ one }: { one: Case }) {
  const [editor, setEditor] = useState<Editor | null>(null);
  const show = useMemo(() => ({ kind: 'page' as const, hint: 'Write, or press / to put something in', covered: { top: 56 }, find, add, picture, open: (to: unknown) => void opened.push(to) }), []);
  if (editor) Object.assign(window, { editor, opened });
  return (
    <div className="bench-page">
      <div className="bench-top">{editor && <EditorBar editor={editor} />}</div>
      <TextEditor id={one.id} file={one.text} locked={one.locked ?? false} show={show} Card={Card} onReady={setEditor} />
    </div>
  );
}

function Bench() {
  const one = CASES.find(({ id }) => id === location.hash.slice(2));
  if (one) return <Shown one={one} />;
  return <nav className="bench-list">{CASES.map(({ id, name }) => <a key={id} href={`#/${id}`}>{name}</a>)}</nav>;
}

addEventListener('hashchange', () => location.reload());
const root = document.querySelector('#root');
if (root) createRoot(root).render(<StrictMode><Bench /></StrictMode>);
