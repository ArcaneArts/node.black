// A text that is a part of something, such as what a row of a table says. It is
// read and changed in the same place, like a note, and saves by itself.

import { type Entry, useClient } from '@node-black/client';
import { type Editor, TextEditor, weave } from '@node-black/editor';
import { Canvas } from '@node-black/ui';
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { NodeEmbed } from '../embed/embed.tsx';
import { useSetup, useVisit } from '../setup.tsx';
import { textHosts } from '../text.tsx';

/** So long after the last letter it is saved. */
const REST = 1200;

export interface TextPartProps {
  /** Whose text it is. Another one is another text. */
  id: string;
  /** The node it is in. Links with a plain path start at its folder. */
  node: Entry;
  /** As the server has it. */
  text: string;
  /** What it is, and what stands there while it is empty. */
  label: string;
  can: boolean;
  onSave: (text: string) => void;
}

export function TextPart({ id, node, text, label, can, onSave }: TextPartProps) {
  const client = useClient();
  const visit = useVisit();
  const { origin } = useSetup();
  const folder = node.above.at(-1)?.ref;
  const show = useMemo(() => ({ kind: 'page' as const, hint: can ? label : '', ...textHosts(client, node, visit, origin) }), [client, folder, visit, origin, can, label]);
  // After it was opened, the editor has the text.
  const [start] = useState(text);
  const editor = useRef<Editor | null>(null);
  /** What the server has, as far as this knows, and what stands here. */
  const words = useRef({ kept: text, now: text });
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  const keep = useRef(onSave);
  keep.current = onSave;
  const save = useCallback(() => {
    clearTimeout(timer.current);
    const { kept, now } = words.current;
    if (now === kept) return;
    words.current.kept = now;
    keep.current(now);
  }, []);
  // Somebody leaves, or closes the window, before the time is over.
  useEffect(() => {
    addEventListener('pagehide', save);
    return () => {
      removeEventListener('pagehide', save);
      save();
    };
  }, [save]);
  // Somebody else changed it, or it was taken back.
  useEffect(() => {
    const { kept, now } = words.current;
    if (text === kept) return;
    // On the same line, what is typed right now stays. The other is in the history.
    const both = now === kept ? text : (weave(kept, now, text) ?? now);
    words.current = { kept: text, now: both };
    editor.current?.replace(both);
  }, [text]);
  return (
    <Canvas reason="Text is changed right where it is read" label={label}>
      <TextEditor
        id={id} file={start} show={show} locked={!can} Card={NodeEmbed} onSave={save}
        onReady={(one) => { editor.current = one; }}
        onChange={(one) => {
          words.current.now = one.text;
          clearTimeout(timer.current);
          timer.current = setTimeout(save, REST);
        }}
      />
    </Canvas>
  );
}
