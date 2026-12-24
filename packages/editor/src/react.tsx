import { type ComponentType, type Ref, useEffect, useImperativeHandle, useLayoutEffect, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { Editor, type EditorOptions, type Kind } from './editor.ts';

export interface TextEditorProps extends Pick<EditorOptions, 'file' | 'locked' | 'onSave'> {
  show: Kind extends infer One ? (One extends { kind: 'page' } ? Omit<One, 'card'> : One) : never;
  /** Changing this opens the file anew. A new `file` alone is somebody else's change to the same one. */
  id: string;
  onChange?: (editor: Editor) => void;
  /** Draws a node inside a page. */
  Card?: ComponentType<{ address: string; words: string }>;
  ref?: Ref<Editor>;
  /** The editor, once it is there. For a toolbar beside it. */
  onReady?: (editor: Editor | null) => void;
  focus?: boolean;
}

interface Drawn {
  key: number;
  address: string;
  words: string;
  dom: HTMLElement;
}

let next = 0;

export function TextEditor({ file, id, show, locked = false, onChange, onSave, Card, ref, onReady, focus = false }: TextEditorProps) {
  const parent = useRef<HTMLDivElement>(null);
  const [editor, setEditor] = useState<Editor | null>(null);
  const [cards, setCards] = useState<Drawn[]>([]);
  // The editor is made once for a file, so it asks for these when it needs them.
  const latest = useRef({ show, onChange, onSave });
  latest.current = { show, onChange, onSave };

  useLayoutEffect(() => {
    if (!parent.current) return;
    const host = document.createElement('div');
    if (latest.current.show.kind !== 'page') host.style.height = '100%';
    parent.current.append(host);
    const options = latest.current.show;
    const start = performance.now();
    const made: Editor = new Editor({
      parent: host,
      file,
      locked,
      show: options.kind !== 'page' || !Card ? options : {
        ...options,
        card: ({ address, words }, dom) => {
          const key = next++;
          setCards((all) => [...all, { key, address, words, dom }]);
          return () => setCards((all) => all.filter((one) => one.key !== key));
        },
      },
      onChange: () => latest.current.onChange?.(made),
      onSave: () => latest.current.onSave?.(),
    });
    performance.measure('opened', { start });
    setEditor(made);
    if (focus) made.focus();
    return () => {
      made.destroy();
      host.remove();
      setCards([]);
      setEditor(null);
    };
    // Only another file makes another editor.
  }, [id]);

  useEffect(() => editor?.replace(file), [editor, file]);
  useEffect(() => {
    if (editor) editor.locked = locked;
  }, [editor, locked]);
  useEffect(() => onReady?.(editor), [editor]);
  useImperativeHandle<Editor | null, Editor | null>(ref, () => editor, [editor]);

  return (
    <div ref={parent} style={show.kind === 'page' ? undefined : { height: '100%' }}>
      {Card && cards.map(({ key, address, words, dom }) => createPortal(<Card address={address} words={words} />, dom, key))}
    </div>
  );
}
