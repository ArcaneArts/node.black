// Rich text is a file of bytes that is nearly always plain ASCII. The editor
// wants one letter for each byte, so that nothing in it can get lost. What is not
// ASCII is fetched as it is, because as text it has been read as something else.

import { type Answer, type Client, useClient } from '@node-black/client';
import { useEffect, useState } from 'react';
import type { TextKind } from './words.tsx';

const isPlain = (text: string): boolean => /^[\x00-\x7f]*$/.test(text);

/** The same answer, with a letter for each byte. */
export async function lettersOf(client: Client, ref: string, answer: Answer<'read'>): Promise<Answer<'read'>> {
  if (answer.text !== null && isPlain(answer.text)) return answer;
  const got = await fetch(client.wire.address({ ref, rev: answer.rev ?? undefined }));
  if (!got.ok) throw new Error('it could not be read');
  return { ...answer, text: new TextDecoder('x-user-defined').decode(await got.arrayBuffer()).replace(/[\uf780-\uf7ff]/g, (letter) => String.fromCharCode(letter.charCodeAt(0) - 0xf700)) };
}

/** What the editor should show, once it is there. */
export function useLetters(what: TextKind, ref: string, answer: Answer<'read'> | undefined): Answer<'read'> | undefined {
  const client = useClient();
  const [read, setRead] = useState<{ of: Answer<'read'>; as: Answer<'read'> } | null>(null);
  const plain = what !== 'rich' || !answer || (answer.text !== null && isPlain(answer.text));
  useEffect(() => {
    if (plain || !answer) return;
    let here = true;
    lettersOf(client, ref, answer).then((as) => here && setRead({ of: answer, as }), () => {});
    return () => { here = false; };
  }, [plain, answer, ref, client]);
  // Until the newer one is there, the one before it stays.
  return plain ? answer : read?.as;
}
