// Writing and showing something short, for comments and messages. This is what
// `@node-black/editor/small` gives. It must stay small: the editor itself is
// loaded when the first place to write in appears.

import { type ComponentType, useEffect, useImperativeHandle, useLayoutEffect, useRef, useState } from 'react';
import './words.css';
import { createPortal } from 'react-dom';
import type { Hosts } from './markdown/hosts.ts';
import { Said, type SaidHosts } from './said.tsx';
import type { SmallEditor } from './small-editor.ts';
import type { WritingProps } from './writing.ts';

export { linksIn, mentionsIn, wordsIn } from './markdown/outline.ts';
export type { Offered } from './markdown/hosts.ts';
export { Said, type SaidHosts } from './said.tsx';
export type { WritingHandle, WritingProps } from './writing.ts';

export interface SmallHosts extends SaidHosts, Pick<Hosts, 'find' | 'ours'> {}

/** Both parts for the app to put into its host. Make them once. */
export function writing(all: SmallHosts): { Writing: ComponentType<WritingProps>; Said: ComponentType<{ text: string }> } {
  return {
    Writing: (props) => <WritingPlace {...props} all={all} />,
    Said: ({ text }) => <Said text={text} hosts={all} />,
  };
}

type Loaded = typeof import('./small-editor.ts');
let loaded: Loaded | null = null;
let loading: Promise<Loaded> | null = null;
const load = () => (loading ??= import('./small-editor.ts').then((found) => (loaded = found)));

interface Drawn {
  key: number;
  address: string;
  words: string;
  dom: HTMLElement;
}
let next = 0;

function WritingPlace({ all, ...props }: WritingProps & { all: SmallHosts }) {
  const { label, start, enter, ref } = props;
  const place = useRef<HTMLDivElement>(null);
  const plain = useRef<HTMLTextAreaElement>(null);
  const editor = useRef<SmallEditor | null>(null);
  const latest = useRef(props);
  latest.current = props;
  const [ready, setReady] = useState(loaded !== null);
  const [text, setText] = useState(start);
  /** What is written now, in whichever of the two it is. */
  const kept = useRef(start);
  const [cards, setCards] = useState<Drawn[]>([]);
  const { Card } = all;

  useLayoutEffect(() => {
    let here = true;
    let made: SmallEditor | null = null;
    const make = ({ SmallEditor }: Loaded, box: HTMLTextAreaElement | null) => {
      const parent = place.current;
      if (!parent) return;
      const words = kept.current;
      const from = latest.current.above ? 0 : words.length;
      // The editor is empty for a moment while it is made. Whatever is above the
      // bar would move down into that gap, and not all of it back.
      parent.style.minHeight = `${parent.offsetHeight}px`;
      made = new SmallEditor({
        parent,
        text: words,
        selection: box ? { from: box.selectionStart, to: box.selectionEnd } : { from, to: from },
        now: () => ({
          ...latest.current,
          onText: (to) => {
            kept.current = to;
            latest.current.onText(to);
          },
        }),
        ...(all.find ? { find: all.find } : {}),
        ...(all.open ? { open: all.open } : {}),
        ...(all.picture ? { picture: all.picture } : {}),
        ...(all.ours ? { ours: all.ours } : {}),
        ...(Card ? {
          card: ({ address, words: about }, dom) => {
            const key = next++;
            setCards((now) => [...now, { key, address, words: about, dom }]);
            return () => setCards((now) => now.filter((one) => one.key !== key));
          },
        } : {}),
      });
      editor.current = made;
      parent.style.minHeight = '';
      // The plain field is still there, so the focus goes from one to the other
      // and a phone keeps its keyboard up.
      if (box && box === document.activeElement) made.view.focus();
      setReady(true);
    };
    const swap = (found: Loaded) => {
      const box = plain.current;
      if (!here) return;
      // Never in the middle of a letter that is being put together.
      if (box?.dataset['composing']) return void box.addEventListener('compositionend', () => setTimeout(() => swap(found)), { once: true });
      make(found, box);
    };
    if (loaded) make(loaded, null);
    else void load().then(swap);
    return () => {
      here = false;
      editor.current = null;
      made?.view.destroy();
      setCards([]);
    };
    // One editor for as long as the bar is there. It asks for the rest when it needs it.
  }, []);
  useEffect(() => { editor.current?.call(label); }, [label, ready]);

  useEffect(() => editor.current?.call(label), [label, ready]);

  const write = (to: string) => {
    kept.current = to;
    setText(to);
    latest.current.onText(to);
  };
  useImperativeHandle(ref, () => ({
    focus: () => (editor.current ? editor.current.view.focus() : plain.current?.focus()),
    clear: () => (editor.current ? editor.current.clear() : write('')),
    swap: (words, by) => {
      if (editor.current) return editor.current.swap(words, by);
      const from = kept.current.lastIndexOf(words);
      if (from >= 0 && words !== '') write(kept.current.slice(0, from) + by + kept.current.slice(from + words.length));
    },
    put: (words) => {
      if (editor.current) return editor.current.put(words);
      const box = plain.current;
      write(`${text.slice(0, box?.selectionStart)}${words}${text.slice(box?.selectionEnd ?? text.length)}`);
      box?.focus();
    },
  }), [text]);

  return (
    <div className="ed-writing ed-editor" ref={place}>
      {!ready && (
        <div className="ed-writing-plain" data-value={text}>
          <textarea
            ref={plain}
            rows={1}
            value={text}
            placeholder={label}
            aria-label={label}
            onChange={(e) => write(e.target.value)}
            onCompositionStart={(e) => (e.currentTarget.dataset['composing'] = 'yes')}
            onCompositionEnd={(e) => delete e.currentTarget.dataset['composing']}
            onKeyDown={(e) => {
              if (e.nativeEvent.isComposing) return;
              if (e.key === 'ArrowUp' && text === '' && props.onUp) {
                e.preventDefault();
                return props.onUp();
              }
              if (e.key !== 'Enter' || (e.shiftKey ? true : enter === 'breaks' && !e.metaKey && !e.ctrlKey)) return;
              e.preventDefault();
              props.onSend();
            }}
          />
        </div>
      )}
      {Card && cards.map(({ key, address, words, dom }) => createPortal(<Card address={address} words={words} />, dom, key))}
    </div>
  );
}
