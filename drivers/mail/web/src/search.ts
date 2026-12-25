// Finding mail by its words. Names, subjects and first words are asked for
// here, and the text itself through the search over everything. That one also
// understands `from:mika has:file "these words"`.

import { ahead } from '@node-black/app';
import { type Entry, nodeOf, type Only, partOf, useAsk, useAskAll } from '@node-black/client';
import { useEffect, useMemo, useState } from 'react';
import { type Talk, talkOf } from './model.ts';

const FIELDS = ['subject', 'name', 'from', 'start'] as const;

/** Waits until somebody stops typing. */
function useSettled(text: string): string {
  const [settled, setSettled] = useState(text);
  useEffect(() => {
    const timer = setTimeout(() => setSettled(text), 160);
    return () => clearTimeout(timer);
  }, [text]);
  return settled;
}

/** Whether it is only words, without anything that narrows them. */
export const isPlain = (text: string): boolean => !/["“”„]|(^|\s)-[\p{L}\p{N}]|(^|\s)\p{L}[\p{L}\p{N}_]*:\S/u.test(text);

export function useSearch(inboxes: readonly Entry[], typed: string, on: { unread: boolean; assigned: string | undefined }): { talks: readonly Talk[]; loading: boolean } {
  const text = useSettled(typed.trim());
  const refs = inboxes.map((one) => one.ref);
  const more: Only[] = on.unread ? [{ field: 'unread', is: 'there', value: null }] : [];
  // Each word has to be somewhere, and each field is one question.
  const [first = '', ...rest] = text.split(/\s+/);
  const asks = !isPlain(text) || text === '' ? [] : inboxes.flatMap((inbox) => FIELDS.map((field) => ({ ref: inbox.ref, query: { kind: 'message', only: [{ field, is: 'has' as const, value: rest.length === 0 ? first : text }, ...more], sort: [{ field: 'at', down: true }], limit: 60 } })));
  const near = useAskAll('query', asks);
  const { data: far, loading } = useAsk('search', text.length < 3 ? null : { text, ahead: ahead(), limit: 60, ...(inboxes.length === 1 && inboxes[0] ? { under: inboxes[0].ref } : { kind: 'inbox' }) });
  // From messages to the conversations they are in.
  const found = useMemo(() => {
    const out = new Map<string, Set<string>>();
    near.forEach(({ data }, i) => {
      const inbox = inboxes[Math.floor(i / FIELDS.length)];
      if (inbox) for (const one of data?.items ?? []) (out.get(inbox.ref) ?? out.set(inbox.ref, new Set()).get(inbox.ref))?.add(String(one.fields.thread));
    });
    return out;
  }, [near, inboxes]);
  const hits = (far?.items ?? []).flatMap((one) => {
    const part = partOf(one.ref);
    return part.kind === 'record' && part.type === 'message' && refs.includes(one.entry.ref) ? [{ ref: one.ref }] : [];
  });
  const records = useAskAll('get_record', hits);
  // A copy, because what was found for the last words is not true for these.
  const all = new Map([...found].map(([ref, ids]) => [ref, new Set(ids)]));
  for (const { data } of records) if (data && (!on.unread || data.record.fields.unread === true)) {
    const at = hits[records.findIndex((one) => one.data === data)]?.ref;
    const ref = at && `node:${nodeOf(at)}`;
    if (ref) (all.get(ref) ?? all.set(ref, new Set()).get(ref))?.add(String(data.record.fields.thread));
  }
  const threads = [...all].flatMap(([ref, ids]) => [...ids].map((id) => ({ inbox: inboxes.find((one) => one.ref === ref), ref: `${ref}#thread/${id}` })));
  const answers = useAskAll('get_record', threads.map(({ ref }) => ({ ref })));
  const talks = useMemo(() => answers.flatMap(({ data }, i): Talk[] => {
    const inbox = threads[i]?.inbox;
    return data && inbox ? [talkOf(inbox, data.record)] : [];
  }).filter((one) => on.assigned === undefined || one.assigned === on.assigned).sort((a, b) => b.at - a.at), [answers, on.assigned]);
  return { talks, loading: loading || near.some((one) => one.loading) || answers.some((one) => one.loading) || text !== typed.trim() };
}
