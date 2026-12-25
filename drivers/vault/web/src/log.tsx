// Who looked into a vault, and at what. For its Admins, and only while it is open:
// the log of the server knows entries by their ID, and in here they have names.

import { type Answer, partOf, useClient } from '@node-black/client';
import { Facts, List, Loading, Nothing, type Row, show, useWords } from '@node-black/ui';
import { useEffect, useMemo, useState } from 'react';
import type { Item, Session } from './session.ts';
import { whyNot } from './session.ts';
import { InVault } from './forms.tsx';

type Line = Answer<'opened'>['items'][number];
/** The core only knows that somebody was there. */
const QUIET = 'opened it';

export function askLog(session: Session, ref: string, items: readonly Item[]): void {
  show((close) => <InVault session={session} title="Who looked" onClose={close}>{() => <Log vault={ref} items={items} />}</InVault>);
}

function Log({ vault, items }: { vault: string; items: readonly Item[] }) {
  const client = useClient();
  const { ago, moment } = useWords();
  const [all, setAll] = useState<readonly Line[]>();
  const [why, setWhy] = useState('');
  useEffect(() => {
    // Asked each time and kept nowhere, like everything else about a vault.
    client.wire.run('opened', { ref: vault as Line['ref'], limit: 200 }).then((page) => setAll(page.items), (e: unknown) => setWhy(whyNot(e)));
  }, [client, vault]);
  const names = useMemo(() => new Map(items.map((one) => [one.id, one.seen.title])), [items]);
  if (why) return <Nothing title="It cannot be shown">{why}</Nothing>;
  if (!all) return <Loading as="side" />;
  const rows = all.map((one, i): Row & { one: Line } => {
    const part = partOf(one.ref);
    const what = part.kind === 'record' ? (names.get(part.id) ?? 'An entry that is gone') : undefined;
    return { id: String(i), one, face: one.who.user?.id, name: one.who.user?.name ?? 'Somebody', aside: one.who.through ? `through ${one.who.through.name}` : undefined, note: [one.did ?? QUIET, what].filter(Boolean).join(': '), end: ago(one.last) };
  });
  if (rows.length === 0) return <Nothing title="Nobody has looked yet" />;
  return <List label="Who looked" rows={rows} few={30} unfold={({ one }) => <Facts facts={[{ name: 'First', value: moment(one.at) }, { name: 'Last', value: moment(one.last) }, { name: 'How often', value: String(one.times) }]} />} />;
}
