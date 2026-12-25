// A file from another program, as text to read. The server takes it apart and
// gives Markdown, so Word, a sheet, a mail and a web page all look like a page
// here. How they look in the program that made them stays there.

import { type FoundAt, NodeEmbed, placeOf, textHosts } from '@node-black/app';
import { type Entry, useAsk, useClient } from '@node-black/client';
import { TextEditor } from '@node-black/editor';
import { Canvas, Loading } from '@node-black/ui';
import { type ReactNode, useMemo } from 'react';

export function Reading({ node, found, not }: {
  node: Entry;
  /** The words somebody came for. */
  found: FoundAt | null;
  /** What to show if there is nothing to read, such as in a locked file. */
  not: (why: string) => ReactNode;
}) {
  const client = useClient();
  const { data, error } = useAsk('read', { ref: `${node.ref}/text.md` });
  const folder = node.above.at(-1)?.ref;
  const show = useMemo(() => ({ kind: 'page' as const, ...textHosts(client, node) }), [client, folder]);
  const text = data?.text;
  const marks = useMemo(() => {
    const at = found && text ? placeOf(text, found.words, found.near) : null;
    return found && at ? [{ id: 'found', who: '', quote: '', at }] : [];
  }, [text, found?.words, found?.near]);
  if (error) return not(whyNot(error));
  if (!data) return <Loading />;
  if (data.text === null) return not('This is too long to show here.');
  if (data.text.trim() === '') return not('There is no text in it.');
  return (
    <Canvas reason="The text of a file from another program" label={node.name}>
      <TextEditor id={`${node.ref}/text.md`} file={data.text} show={show} locked Card={NodeEmbed} talks={marks} chosenTalk={marks[0]?.id ?? null} onTalk={() => found?.done()} />
    </Canvas>
  );
}

/** What the server said, for people. */
export function whyNot(error: unknown): string {
  const said = typeof error === 'object' && error !== null && 'message' in error ? String(error.message) : '';
  if (/password/i.test(said)) return 'It has a password.';
  if (/without any text|scan/i.test(said)) return 'It has no text in it, only pictures of pages.';
  if (/too (?:much|large)/i.test(said)) return 'It is too large to show here.';
  if (/damaged|not (?:a|an) /i.test(said)) return 'It is damaged, or something else than its name says.';
  return 'It cannot be shown here.';
}
