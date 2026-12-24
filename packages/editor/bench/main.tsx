import '../../../drafts/src/shared/theme.css';
import '../src/editor.css';
import './bench.css';
import { StrictMode, useEffect, useMemo, useRef, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { Compare, type Editor, EditorBar, TextEditor } from '../src/index.ts';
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

function Shown({ one }: { one: Case }) {
  if (one.is === 'page') return <Page one={one} />;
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
