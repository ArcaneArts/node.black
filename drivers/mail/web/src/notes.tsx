// What colleagues say to each other about a conversation. It belongs to the core,
// and the driver never sees it. So there is no way for it to end up in a mail.

import { type Entry, refToRecord, useAsk, useAskAll, useClient } from '@node-black/client';
import { Comments, say, Section, type Talk, Text } from '@node-black/ui';
import { useMemo, useState } from 'react';
import type { Letter } from './model.ts';

export function Notes({ inbox, letters }: { inbox: Entry; letters: readonly Letter[] }) {
  const client = useClient();
  // A message keeps its ID wherever it goes, and a conversation does not.
  const refs = useMemo(() => letters.map((one) => refToRecord(inbox.ref, 'message', one.id)), [letters, inbox.ref]);
  const answers = useAskAll('comments', refs.map((ref) => ({ ref })));
  const { data: access } = useAsk('get_access', { ref: inbox.ref });
  const [chosen, setChosen] = useState<string | null>(null);
  const threads = useMemo(() => answers.flatMap(({ data }, i) => (data?.items ?? []).filter((one) => one.ref === refs[i])), [answers, refs]);
  const talks = useMemo(() => threads.flatMap((one): Talk[] => {
    const [first, ...rest] = one.remarks.map((each) => ({ id: each.id, who: each.who.user?.id ?? '', at: each.at, text: each.text }));
    return first ? [{ id: one.id, remarks: [first, ...rest] }] : [];
  }).sort((a, b) => a.remarks[0].at - b.remarks[0].at), [threads]);
  const newest = refs.at(-1);
  // Alone in an inbox there is nobody to tell.
  if (!newest || (talks.length === 0 && (access?.users.length ?? 0) < 2)) return null;
  const about = (id: string) => threads.find((one) => one.id === id)?.ref ?? newest;
  return (
    <Section title="Among yourselves">
      <Text quiet small>Only people who can open this inbox see these comments. They are never sent.</Text>
      <Comments
        talks={talks} chosen={chosen} onChoose={setChosen}
        onWrite={(text) => say('Comment added', client.do('comment', { ref: newest, text }).undo)}
        onReply={(thread, text) => { client.do('comment', { ref: about(thread), thread, text }); }}
        onDone={(thread) => say('Comment done', client.do('resolve', { ref: about(thread), thread, on: true }).undo)}
        not={inbox.level === 'read' ? <Text quiet>Commenting needs Write.</Text> : undefined}
      />
    </Section>
  );
}
