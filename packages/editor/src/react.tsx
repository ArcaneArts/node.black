import { type ComponentType, type Ref, useEffect, useImperativeHandle, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { openText, open } from './bytes.ts';
import { Editor, type EditorOptions, type Kind } from './editor.ts';
import { alone, type Keep } from './live/alone.ts';
import { KeysBar } from './keysbar.tsx';
import { changedSince } from './markdown/changes.ts';
import { Live, type LiveNow, type LiveOptions } from './live/live.ts';
import type { Quote, Talk } from './talks.ts';

export interface TextEditorProps extends Pick<EditorOptions, 'file' | 'locked' | 'onSave'> {
  show: Kind extends infer One ? (One extends { kind: 'page' } ? Omit<One, 'card'> : One) : never;
  /** Changing this opens the file anew. A new `file` alone is somebody else's change to the same one. */
  id: string;
  onChange?: (editor: Editor) => void;
  /** Words from somebody else came in. */
  onTheirs?: (editor: Editor) => void;
  /** Draws a node inside a page. */
  Card?: ComponentType<{ address: string; words: string }>;
  ref?: Ref<Editor>;
  /** The editor, once it is there. For a toolbar beside it. */
  onReady?: (editor: Editor | null) => void;
  focus?: boolean;
  /** Works on the file with others. The server saves it, so `file` is only what
   * to show until the server answers, and nobody has to save. `keep` holds what
   * was typed without a connection, for when the page is closed meanwhile. */
  live?: Pick<LiveOptions, 'connect'> & { keep?: Keep };
  onLive?: (now: LiveNow) => void;
  /** An older version of this page. What changed since is marked. */
  was?: string;
  /** Comments on words of this text. They are marked, and stay with the words. */
  talks?: readonly Talk[];
  /** The one that is open beside the text. */
  chosenTalk?: string | null;
  /** Somebody pressed marked words. */
  onTalk?: ((id: string) => void) | undefined;
  /** Offers a comment on what is selected. */
  onQuote?: ((it: Quote) => void) | undefined;
}

interface Drawn {
  key: number;
  address: string;
  words: string;
  dom: HTMLElement;
}

let next = 0;
const NONE: readonly Talk[] = [];

export function TextEditor({ file, id, show, locked = false, onChange, onTheirs, onSave, Card, ref, onReady, focus = false, live, onLive, was, talks = NONE, chosenTalk = null, onTalk, onQuote }: TextEditorProps) {
  const parent = useRef<HTMLDivElement>(null);
  const [editor, setEditor] = useState<Editor | null>(null);
  const [cards, setCards] = useState<Drawn[]>([]);
  // The editor is made once for a file, so it asks for these when it needs them.
  const latest = useRef({ show, onChange, onTheirs, onSave, onLive, onTalk, onQuote });
  latest.current = { show, onChange, onTheirs, onSave, onLive, onTalk, onQuote };
  /** What the server says about writing. */
  const [barred, setBarred] = useState(false);

  useLayoutEffect(() => {
    if (!parent.current) return;
    const host = document.createElement('div');
    if (latest.current.show.kind !== 'page' && latest.current.show.kind !== 'rich') host.style.height = '100%';
    parent.current.append(host);
    const options = latest.current.show;
    let made: Editor | null = null;
    let shared: Live | null = null;
    let here = true;
    setBarred(false);
    const store = live?.keep && alone(live.keep, id, true);
    const make = (kept: string | null) => {
      if (!here) return;
      const start = performance.now();
      const text = typeof file === 'string' ? openText(file).text : open(file).text;
      shared = live ? new Live({
        connect: live.connect,
        ...(store ? { store } : {}),
        onNow: (now) => {
          setBarred(!now.canWrite || now.how === 'over');
          latest.current.onLive?.(now);
        },
      }) : null;
      const begun = shared?.start(text, kept);
      const editor: Editor = new Editor({
        parent: host,
        file: begun ? begun.text : file,
        locked,
        show: options.kind !== 'page' || !Card ? options : {
          ...options,
          card: ({ address, words }, dom) => {
            const key = next++;
            setCards((all) => [...all, { key, address, words, dom }]);
            return () => setCards((all) => all.filter((one) => one.key !== key));
          },
        },
        onChange: () => latest.current.onChange?.(editor),
        onTheirs: () => latest.current.onTheirs?.(editor),
        onSave: () => latest.current.onSave?.(),
        talking: () => latest.current,
        extra: [begun ? begun.extension : [], was !== undefined && options.kind === 'page' ? changedSince(openText(was).text) : []],
      });
      made = editor;
      performance.measure('opened', { start });
      setEditor(editor);
      shared?.attach(editor.view);
      if (focus) {
        // Where somebody goes on writing.
        editor.view.dispatch({ selection: { anchor: editor.view.state.doc.length } });
        editor.focus();
      }
    };
    // Something typed here may never have reached the server.
    if (store) void store.read().then(make, () => make(null));
    else make(null);
    return () => {
      here = false;
      shared?.end();
      store?.close();
      made?.destroy();
      host.remove();
      setCards([]);
      setEditor(null);
    };
    // Only another file makes another editor.
  }, [id]);

  useEffect(() => {
    if (!live) editor?.replace(file);
  }, [editor, file, live === undefined]);
  useEffect(() => {
    if (editor) editor.locked = locked || barred;
  }, [editor, locked, barred]);
  useEffect(() => editor?.talks(talks, chosenTalk), [editor, talks, chosenTalk]);
  useEffect(() => onReady?.(editor), [editor]);
  useImperativeHandle<Editor | null, Editor | null>(ref, () => editor, [editor]);

  return (
    <div ref={parent} style={show.kind === 'page' || show.kind === 'rich' ? undefined : { height: '100%' }}>
      {editor && !locked && !barred && <KeysBar editor={editor} />}
      {Card && cards.map(({ key, address, words, dom }) => createPortal(<Card address={address} words={words} />, dom, key))}
    </div>
  );
}

export interface PageChangesProps extends Pick<TextEditorProps, 'Card'> {
  before: string;
  after: string;
  /** What the page may ask of the program around it, as in `TextEditor`. */
  show?: Omit<Extract<TextEditorProps['show'], { kind: 'page' }>, 'kind'>;
}

/** What one version of a page changed, in the page as it looks when it is done. */
export function PageChanges({ before, after, show, Card }: PageChangesProps) {
  const id = useMemo(() => `changes ${next++}`, [before, after]);
  const page = useMemo(() => ({ kind: 'page' as const, ...show }), [show]);
  return <TextEditor id={id} file={after} was={before} show={page} locked {...(Card ? { Card } : {})} />;
}
