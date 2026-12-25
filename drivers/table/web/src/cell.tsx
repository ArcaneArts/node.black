// What a cell looks like. The words come from `say`, and what has a face or a
// color of its own is drawn.

import { nodeOf, refOf, useNode } from '@node-black/client';
import { Face, type Tint, usePerson } from '@node-black/ui';
import { Check, File, Star } from 'lucide-react';
import { memo } from 'react';
import { choiceOf } from './change.ts';
import { type Field, numeric, type Row } from './model.ts';
import { isPeople, listOf, type Names, say } from './say.ts';

// inside a canvas: a choice in a cell, with its color
export function Pill({ name, tint, group }: { name: string; tint?: Tint | undefined; group?: string }) {
  return <span className="tb-pill" data-group={group || undefined} style={tint && { '--tint': `var(--tint-${tint})` }}>{(tint || group) && <i aria-hidden />}<span>{name}</span></span>;
}

// inside a canvas: a person in a cell
function Somebody({ id, named }: { id: string; named: boolean }) {
  const { name } = usePerson(id);
  return <span className="tb-person" title={named ? undefined : name}><Face who={id} size="small" />{named && <span>{name}</span>}</span>;
}

// Only the core knows its name, and whether this person may see it.
// inside a canvas: something in the tree that a cell leads to
function LinkTo({ to }: { to: string }) {
  const { data, error, loading } = useNode(refOf(nodeOf(to)));
  return <span className="tb-to" data-shut={error !== undefined || undefined}>{data?.name ?? (error ? 'No access' : loading ? ' ' : to)}</span>;
}

// inside a canvas: what is in one cell
export const CellView = memo(function CellView({ field, row, names }: { field: Field; row: Row; names: Names }) {
  const value = row.values[field.id];
  // A text that did not fit when the type of the column was changed.
  const old = row.values[`${field.id}__was`];
  if ((value === null || value === undefined) && typeof old === 'string') return <span className="tb-old" title="This did not fit the type of the column">{old}</span>;
  if (field.type === 'checkbox') return <span className="tb-check" data-on={value === true || undefined}>{value === true && <Check size={12} strokeWidth={3} aria-hidden />}</span>;
  if (field.error !== undefined) return <span className="tb-old" title={field.error}>Does not work</span>;
  if (value === null || value === undefined) return null;
  if (isPeople(field)) {
    const all = listOf(value);
    return <span className="tb-several">{all.slice(0, 5).map((id) => <Somebody key={id} id={id} named={all.length === 1} />)}{all.length > 5 && <span>+{all.length - 5}</span>}</span>;
  }
  switch (field.type) {
    case 'status': case 'one_of': {
      const choice = choiceOf(field, value);
      return <Pill name={choice?.name ?? String(value)} tint={choice?.tint} group={field.type === 'status' ? (choice?.group ?? '') : ''} />;
    }
    case 'several_of': return <span className="tb-several">{listOf(value).map((id) => { const choice = choiceOf(field, id); return <Pill key={id} name={choice?.name ?? id} tint={choice?.tint} />; })}</span>;
    case 'link': return <span className="tb-several">{listOf(value).map((ref) => <LinkTo key={ref} to={ref} />)}</span>;
    case 'relation': return <span className="tb-several">{listOf(value).map((ref) => { const title = names.title(ref); return <span key={ref} className="tb-to" data-shut={title === null || undefined}>{title ?? (title === null ? 'No access' : ' ')}</span>; })}</span>;
    case 'files': return <span className="tb-several">{say(field, row, names).split(', ').map((name, i) => <span key={`${name}${i}`} className="tb-to"><File size={12} aria-hidden />{name}</span>)}</span>;
    case 'progress': {
      if (typeof value !== 'number') break;
      return <span className="tb-progress"><i style={{ '--full': value / 100 }} aria-hidden /><span>{say(field, row, names)}</span></span>;
    }
    case 'rating': {
      if (typeof value !== 'number') break;
      return <span className="tb-rating" role="img" aria-label={`${value} of ${field.max}`}>{Array.from({ length: field.max }, (_, i) => <Star key={i} size={13} data-on={i < value || undefined} aria-hidden />)}</span>;
    }
    default: break;
  }
  return <span className="tb-text" data-number={numeric(field) || undefined}>{say(field, row, names)}</span>;
});
