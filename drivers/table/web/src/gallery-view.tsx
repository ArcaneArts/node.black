// A view as pictures: what is in a column of files stands over the name.

import { nodeOf, refToRecord, useClient } from '@node-black/client';
import { Browse, Canvas, type Thing, useWords } from '@node-black/ui';
import { useCallback, useEffect, useMemo, useState } from 'react';
import { smallOf } from './card.ts';
import type { Column, Field, Looked, Row, View } from './model.ts';
import type { RowStore } from './rows.ts';
import { listOf, type Names, say } from './say.ts';
import './table.css';

/** Where there is no picture, the first few things a row says. */
function Few({ id, row, columns, without, names }: { id: string; row: Row; columns: readonly Column[]; without: string | undefined; names: Names }) {
  const some = columns.map((one) => one.field).filter((one) => !['title', 'files', 'link', 'checkbox'].includes(one.type) && one.id !== 'title' && one.id !== without).map((field) => ({ field, text: say(field, row, names) })).filter((one) => one.text !== '').slice(0, 4);
  return (
    <Canvas reason="A few fields of a row, in the place of a picture" label={`Fields of ${String(row.values.title ?? id)}`}>
      <div className="tb-few">{some.map(({ field, text }) => <p key={field.id}><span>{field.name}</span>{text}</p>)}</div>
    </Canvas>
  );
}

const PAGE = 200;
interface Shown { id: string; row: Row | undefined }

export function GalleryView({ label, node, fields, columns, view, looked, store, names, now, onOpen }: { label: string; node: string; fields: readonly Field[]; columns: readonly Column[]; view: View | undefined; looked: Looked; store: RowStore; names: Names; now: number; onOpen: (id: string) => void }) {
  const client = useClient();
  const words = useWords();
  const [most, setMost] = useState(PAGE);
  const cover = fields.find((one) => one.id === view?.fields.cover) ?? fields.find((one) => one.type === 'files');
  const ids = useMemo(() => (looked.order ?? []).slice(0, most), [looked, most]);
  useEffect(() => store.see(ids), [store, ids]);
  const draw = useCallback(({ id, row }: Shown): Thing => {
    if (!row) return { id, name: ' ' };
    const small = smallOf(row, columns, words, now);
    const [blob] = cover ? listOf(row.values[cover.id]) : [];
    const about = cover && blob ? (row.values[`${cover.id}__about`] as Record<string, { type?: string; name?: string }> | undefined)?.[blob] : undefined;
    const picture = blob !== undefined && /^image\/|\.(png|jpe?g|gif|webp|avif|svg|heic)$/i.test(about?.type ?? about?.name ?? 'image/') ? client.wire.address({ ref: refToRecord(nodeOf(node), 'row', id), blob }) : undefined;
    return { id, name: small.name, note: [small.when, ...small.tags.map((one) => one.name)].filter((one) => one !== undefined).join(', '), cover: picture ?? <Few id={id} row={row} columns={columns} without={cover?.id} names={names} /> };
  }, [columns, words, now, cover, client, node, names]);
  return <Browse label={label} as="pictures" things={ids.map((id): Shown => ({ id, row: store.row(id) }))} draw={draw} onOpen={({ id }) => onOpen(id)} onEnd={() => setMost((was) => (was < (looked.order?.length ?? 0) ? was + PAGE : was))} />;
}
