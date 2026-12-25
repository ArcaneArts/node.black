// A letter that is a file. The server takes it apart and makes its page safe,
// below the file, so it can be longer than any text and still opens.

import { type FileBody, toRef, useKinds } from '@node-black/app';
import { useAsk, useClient } from '@node-black/client';
import { Heading, List, Loading, Nothing, size, Strip, Text, Thread } from '@node-black/ui';
import { useCallback, useMemo } from 'react';
import { Framed } from './frame.tsx';
import { inWords } from './page.ts';

interface Somebody { name: string | null; address: string }
interface Letter {
  subject: string;
  from: readonly Somebody[];
  to: readonly Somebody[];
  cc: readonly Somebody[];
  at: number | null;
  text: string;
  html: string | null;
  outside: number;
  hidden: boolean;
  files: readonly { path: string; name: string; bytes: number }[];
}

const nameOf = (one: Somebody) => one.name || one.address;

export default function LetterFile({ node }: FileBody) {
  const client = useClient();
  const { leadOf } = useKinds();
  const { data, error } = useAsk('read', { ref: `${node.ref}/letter.json` });
  const letter = useMemo((): Letter | undefined => {
    try {
      return data?.text ? (JSON.parse(data.text) as Letter) : undefined;
    } catch {
      return undefined;
    }
  }, [data?.text]);
  const address = useCallback((path: string) => client.wire.address({ ref: `${node.ref}/${path}` }), [client, node.ref]);
  const page = useMemo(() => letter && { text: letter.text, html: letter.html }, [letter]);
  if (!letter || !page) {
    if (!error && !data) return <Loading as="page" />;
    return <Nothing title={error ? 'This is not a letter' : 'This letter is too long to show here'}>It can be downloaded, and opened with a mail program.</Nothing>;
  }
  const [from, ...more] = letter.from;
  const subject = letter.subject || 'No subject';
  return (
    <>
      <Heading name={subject} />
      {!from && <Strip tone="attention" title={inWords({ what: 'no_sender' })} />}
      {more.length > 0 && <Strip tone="attention" title={inWords({ what: 'several_senders', who: letter.from.map((one) => one.address) })} />}
      {letter.hidden && <Strip tone="attention" title={inWords({ what: 'hidden_text' })} />}
      <Thread
        label={subject} as="letters"
        messages={[{
          id: 'letter', who: { name: from ? nameOf(from) : 'Nobody', address: from?.address ?? '' }, at: letter.at ?? node.changed ?? 0, to: [...letter.to, ...letter.cc].map(nameOf).join(', '),
          body: (
            <>
              <Framed page={page} label={subject} address={address} />
              {letter.outside > 0 && <Text quiet small>{letter.outside === 1 ? 'One picture is' : `${letter.outside} pictures are`} left out. Loading {letter.outside === 1 ? 'it' : 'them'} would tell the sender that somebody looks.</Text>}
              {letter.files.length > 0 && <List label="Files" rows={letter.files.map((one) => ({ ...leadOf({ ...node, ref: `${node.ref}/${one.path}` as typeof node.ref, name: one.name, kind: 'file', rev: null }), id: one.path, name: one.name, note: size(one.bytes), to: toRef(`${node.ref}/${one.path}`) }))} />}
            </>
          ),
        }]}
      />
    </>
  );
}
