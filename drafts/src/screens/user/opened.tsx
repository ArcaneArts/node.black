import { ArrowLeft, Search, X } from 'lucide-react';
import { useMemo, useRef, useState } from 'react';
import { ago, count, day } from '../../data/time.ts';
import type { Item } from '../../data/types.ts';
import { useLines } from '../tree/view.ts';
import { KindIcon } from '../../shared/marks.tsx';
import { useMedia } from '../../shared/media.ts';
import { atPath, get, pathOf } from '../../shared/store.ts';
import type { Opened } from './data.ts';
import { type Look, Reach } from './map.tsx';
import { type Spot, within } from './reach.ts';

/** The real thing in the tree if there is one. The archive is not searched,
 * because it has 50,000 things in it. */
const itemOf = (one: Opened): Item =>
  (one.on === 'archive' ? undefined : atPath(`${pathOf(one.on)}/${one.name}`))
  ?? { id: one.id, name: one.name, kind: one.kind, parent: one.on, bytes: 0, by: 'sam', at: one.at, sync: 'online', seed: Number(/\d+/.exec(one.name)?.[0] ?? 1) - 1 };

/** One thing it opened. The same row in the short list and the long one. */
export function Line({ one, href, top }: { one: Opened; href: (path: string) => string; top?: string }) {
  const item = itemOf(one);
  const folder = pathOf(one.on).slice(1);
  return (
    <a className="usr-row" href={href(`/${folder}/${one.name}`)} style={top ? { position: 'absolute', top } : undefined}>
      <KindIcon item={item} />
      <b title={one.name.length > 40 ? one.name : undefined}>{one.name}</b>
      <span className="usr-in">{folder}</span>
      <span className="usr-did">{one.did}</span>
      <time>{ago(one.at)}</time>
      <small>{one.did}, {folder}</small>
    </a>
  );
}

/** Everything one of them opened, with the map beside it to narrow it down. */
export function AllOpened({ name, all, map, look, on, href, onBack, onNarrow }: {
  name: string;
  all: Opened[];
  map: Spot;
  look: (id: string) => Look;
  /** Only this folder. */
  on: string | null;
  href: (path: string) => string;
  onBack: () => void;
  onNarrow: (id: string | null) => void;
}) {
  const [words, setWords] = useState('');
  const [changed, setChanged] = useState(false);
  const scroller = useRef<HTMLDivElement>(null);
  const box = useRef<HTMLDivElement>(null);
  const phone = useMedia('(max-width: 699px)');
  const height = phone ? 60 : 36;
  const view = useLines(scroller, box, height);

  const found = useMemo(() => {
    const like = words.trim().toLowerCase();
    return all.filter((one) => (!on || within(one.on, on)) && (!changed || one.did !== 'Opened') && (!like || one.name.toLowerCase().includes(like)));
  }, [all, on, words, changed]);
  const oldest = found.at(-1);

  return (
    <div className="usr usr-all">
      <div
        className="scroll usr-main"
        ref={scroller}
        onScroll={(e) => e.currentTarget.toggleAttribute('data-over', e.currentTarget.scrollTop > 1)}
      >
        <header className="usr-bar">
          <div className="feather" aria-hidden><i /><i /><i /></div>
          <button type="button" className="icon" aria-label="Back to the account" onClick={onBack}><ArrowLeft size={18} /></button>
          <h1 title={name}>Opened by {name}</h1>
        </header>
        <div className="usr-find">
          <label>
            <Search size={16} aria-hidden />
            <input value={words} placeholder="Find by name" aria-label="Find by name" spellCheck={false} onChange={(e) => setWords(e.target.value)} />
          </label>
          <label className="usr-only"><input type="checkbox" role="switch" className="switch" checked={changed} onChange={() => setChanged(!changed)} />Only changes</label>
          {on && <button type="button" className="button" onClick={() => onNarrow(null)}>In {get(on).name}<X size={14} aria-label="Everywhere" /></button>}
          <span className="muted">{count(found.length, 'time')}{oldest ? ` since ${day(oldest.at)}` : ''}</span>
        </div>
        <div ref={box} className="usr-lines" role="list" aria-label="What it opened" style={{ height: height * found.length }}>
          {found.slice(view.from, view.to).map((one, i) => (
            <div key={one.id} role="listitem"><Line one={one} href={href} top={`${(view.from + i) * height}px`} /></div>
          ))}
        </div>
        {found.length === 0 && <p className="usr-none">Nothing like that in 30 days.</p>}
      </div>
      <aside className="usr-side">
        <h2>Pick a folder to see only what is in it</h2>
        <Reach map={map} look={look} label="Folders" menuOn={on} onPress={(spot) => onNarrow(spot.id === on || spot.id === 'root' ? null : spot.id)} />
      </aside>
    </div>
  );
}
