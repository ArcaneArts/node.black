// A form for somebody who has nothing but a link. They see what is asked, and
// nothing else: no other answers, no path, and no names.

import { type Entry, Problem, useAsk, useClient } from '@node-black/client';
import { Loading, Nothing } from '@node-black/ui';
import { useCallback, useEffect, useState } from 'react';
import { readKept, writeKept } from './cookie.ts';
import type { Filled } from './fill.ts';
import { type Asks, type Earlier, Filling } from './filling.tsx';

/** The server takes no larger file from somebody without an account. */
const MOST = 25 * 1024 * 1024;

export default function OpenedForm({ node }: { node: Entry }) {
  const client = useClient();
  const { data, error } = useAsk('call', { ref: node.ref, action: 'show_form', input: {} });
  const [earlier, setEarlier] = useState<Earlier>();
  const look = useCallback((kept = readKept(document.cookie)) => {
    if (!kept) return;
    // An answer that was sealed or deleted since is no news to anybody here.
    void client.do('call', { ref: node.ref, action: 'my_answer', input: { ...kept } }, { quiet: true }).done.then(({ reply }) => {
      const found = reply as { answer: string; values: Earlier['values']; until: number } | null;
      setEarlier(found ? { ...found, key: kept.key } : undefined);
    }, () => {});
  }, [client, node.ref]);
  useEffect(() => look(), [look]);
  const keep = (sent: Filled | null) => {
    if (!sent?.key) return;
    document.cookie = writeKept({ answer: sent.answer, key: sent.key }, sent.until, location.pathname.split('/').slice(0, 3).join('/'), Date.now(), location.protocol === 'https:');
    look({ answer: sent.answer, key: sent.key });
  };
  if (error) return <Nothing title="This form cannot be opened right now">{error instanceof Problem ? error.message : 'Try again in a moment.'}</Nothing>;
  if (!data) return <Loading as="page" />;
  return <Filling node={node.ref} form={data.reply as Asks} earlier={earlier} titled={false} most={MOST} onSent={keep} />;
}
