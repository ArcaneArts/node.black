// The file of a note is called what its title says, for as long as nobody gives
// it a name of its own.

import { headOf, nameFor, titleOf } from '@node-black/app';
import { type Entry, useClient } from '@node-black/client';
import { wordsIn } from '@node-black/editor/small';
import { useCallback, useEffect, useRef } from 'react';

/** Whether a name goes with a title: `Boats.md` and `Boats 2.md` with "Boats". */
export function follows(name: string, title: string): boolean {
  const stem = titleOf(name).toLowerCase();
  if (/^new note(?: \d+)?$/.test(stem)) return true;
  const own = titleOf(nameFor(title)).toLowerCase();
  return stem === own || (stem.startsWith(`${own} `) && /^\d+$/.test(stem.slice(own.length + 1)));
}

/** So long after the last letter of a title the file is renamed. */
const REST = 1500;

/** Give the result every text. */
export function useNaming(node: Entry): (text: string) => void {
  const client = useClient();
  const now = useRef(node);
  now.current = node;
  const title = useRef<string | null>(null);
  const timer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  const settle = useCallback((next: string) => {
    clearTimeout(timer.current);
    const { ref, name, level } = now.current;
    const before = title.current ?? '';
    title.current = next;
    if (!next || level === 'read' || !follows(name, before) || follows(name, next) && !/^new note/i.test(name)) return;
    client.do('move', { ref, name: nameFor(next), rename: true }, { quiet: true });
  }, [client]);
  const waiting = useRef<string | null>(null);
  useEffect(() => () => { if (waiting.current !== null) settle(waiting.current); }, [settle]);
  return useCallback((text: string) => {
    const next = headOf(text, (line) => wordsIn(line, 'file'));
    // What it says when it is opened is nothing new.
    if (title.current === null) { title.current = next; return; }
    if (next === title.current && waiting.current === null) return;
    waiting.current = next;
    clearTimeout(timer.current);
    timer.current = setTimeout(() => { waiting.current = null; settle(next); }, REST);
  }, [settle]);
}
