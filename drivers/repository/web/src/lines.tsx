// Who wrote the line somebody is at.

import type { Entry } from '@node-black/client';
import type { Editor } from '@node-black/editor';
import { Section, Text } from '@node-black/ui';
import { useEffect, useState } from 'react';
import { type Commit, type Place, useLook } from './data.ts';
import { CommitLine } from './history.tsx';
import { usePlaces } from './places.ts';

/** The line the cursor is in, once it rests there. */
function useLine(editor: Editor | null): number | null {
  const [line, setLine] = useState<number | null>(null);
  useEffect(() => {
    if (!editor) return setLine(null);
    // Until somebody goes to a line, or came with a link to one, it is no line.
    const start = editor.view.state.selection.main.head;
    let moved = start > 0;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const look = () => {
      const { doc, selection: { main } } = editor.view.state;
      moved ||= main.head !== start || !main.empty;
      if (!moved) return;
      clearTimeout(timer);
      timer = setTimeout(() => setLine(doc.lineAt(main.head).number), 120);
    };
    look();
    const stop = editor.watch(look);
    return () => { clearTimeout(timer); stop(); };
  }, [editor]);
  return line;
}

export function WhoWrote({ node, place, editor }: { node: Entry; place: Place; editor: Editor | null }) {
  const places = usePlaces(node);
  const line = useLine(editor);
  const { data } = useLook<{ parts: { commit: string }[]; commits: Commit[] }>(node.ref, 'blame', line === null ? null : { at: place.name, path: place.path, line, count: 1 });
  if (!editor) return null;
  const commit = data?.commits.find((one) => one.id === data.parts[0]?.commit);
  return (
    <Section title={line === null ? 'Who wrote this' : `Who wrote line ${line}`} quiet>
      {line === null ? <Text quiet small>Press a line to see.</Text> : commit ? <CommitLine commit={commit} to={places.toCommit(commit.id)} /> : <Text quiet small>Looking</Text>}
    </Section>
  );
}
