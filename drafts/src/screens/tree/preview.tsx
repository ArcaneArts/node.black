import { ArrowRight, KeyRound, UserRoundPlus } from 'lucide-react';
import { ACTIVITY } from '../../data/access.ts';
import { user } from '../../data/people.ts';
import { ago, count, size } from '../../data/time.ts';
import type { Item } from '../../data/types.ts';
import { Art } from '../../shared/art.tsx';
import { Face, Faces, KIND, KindIcon, Where, whereLong } from '../../shared/marks.tsx';
import { bytesOf, inside, opensAsFolder, pathOf, setSync, sharesOn } from '../../shared/store.ts';
import { ask } from './choices.ts';
import { LiveText, offlineLive } from './list.tsx';
import { news } from './rows.ts';

/** The chosen thing, beside the list. Every kind has the same parts in the
 * same order, so the eye learns it once. */
export function Preview({ item, isPlace, offline, onOpen, onShare }: {
  item: Item;
  /** True when nothing is chosen and this is the folder itself. */
  isPlace: boolean;
  offline: boolean;
  onOpen: (item: Item) => void;
  onShare: (item: Item) => void;
}) {
  if (item.closed) {
    return (
      <aside className="preview" aria-label="Preview">
        <h2>{item.name}</h2>
        <p className="muted">You can see that this is here, and nothing else. Dana decides who can open it.</p>
        <div className="does">
          <button type="button" className="button" onClick={() => ask(item)}><KeyRound size={16} />Ask for access</button>
        </div>
      </aside>
    );
  }
  const said = news(item);
  const live = said && offlineLive(said.live, offline);
  const shares = sharesOn(item.id);
  const happened = ACTIVITY.filter((one) => one.on === item.id && !(offline && one.did.includes('now'))).toSorted((a, b) => b.at - a.at);
  const things = inside(item.id).length;
  const always = item.sync === 'always';
  const all = shares.map((one) => user(one.who).name);
  const names = all.length > 6 ? [...all.slice(0, 4), `${all.length - 4} others`] : all;

  return (
    <aside className="preview" aria-label="Preview" key={item.id}>
      <Look item={item} />
      <div className="title">
        <h2>{item.name}</h2>
        <p className="muted">
          {item.id === 'root' ? 'Organization' : KIND[item.kind]}, {item.kind !== 'folder' ? size(bytesOf(item)) : things === 0 ? 'empty' : `${count(things, 'thing')}, ${size(bytesOf(item))}`}
        </p>
      </div>
      {live && <LiveText live={live} from={said?.from} />}
      <div className="does">
        {!isPlace && <button type="button" className="button main" onClick={() => onOpen(item)}>Open<ArrowRight size={16} /></button>}
        <button type="button" className="button" onClick={() => onShare(item)}><UserRoundPlus size={16} />Share</button>
      </div>

      <section>
        <label className="keep">
          <b>Always sync</b>
          <input
            type="checkbox"
            role="switch"
            className="switch"
            checked={always}
            onChange={() => setSync(item.id, always ? 'here' : 'always')}
          />
          <small><Where sync={item.sync} />{whereLong(item.sync)}</small>
        </label>
      </section>

      <section>
        <button type="button" className="who" onClick={() => onShare(item)}>
          <Faces ids={shares.map((one) => one.who)} size={26} />
          <span>{names.length > 0 ? new Intl.ListFormat('en').format(names) : 'Only its owner'}</span>
        </button>
      </section>

      {happened.length > 0 && (
        <section className="lately">
          <h3>Lately</h3>
          {happened.slice(0, 3).map((one) => (
            <p key={`${one.who}${one.at}`}>
              <Face id={one.who} size={20} />
              <span>{user(one.who).name} {one.did}</span>
              {!one.did.includes('now') && <small>{ago(one.at)}</small>}
            </p>
          ))}
        </section>
      )}
      <p className="muted mono">{pathOf(item.id)}</p>
    </aside>
  );
}

/** The biggest part: what the thing looks like. */
function Look({ item }: { item: Item }) {
  if (item.kind === 'picture') return <div className="look"><Art seed={item.seed} /></div>;
  if (item.body) return <div className="look page"><Words text={item.body} code={item.kind === 'text'} /></div>;
  if (item.kind === 'person' || item.kind === 'avatar') {
    return <div className="look person"><Face id={item.id.replace(/^u-/, '')} size={96} ring={item.live !== undefined} /></div>;
  }
  if (item.inside) {
    return (
      <div className="look inside">
        {item.inside.map((one) => (
          <p key={one.title} className={one.tone}><b>{one.title}</b><small>{one.note}</small></p>
        ))}
      </div>
    );
  }
  if (opensAsFolder(item)) return <Space item={item} />;
  return <div className="look blank"><KindIcon item={item} size={44} /></div>;
}

/** What uses the space in a folder, largest first. */
function Space({ item }: { item: Item }) {
  const pictures = inside(item.id).filter((one) => one.kind === 'picture');
  if (pictures.length > 3 && pictures.length > inside(item.id).length * 0.8) {
    return <div className="look mosaic" data-few={pictures.length < 12 || undefined}>{pictures.slice(0, pictures.length < 12 ? 4 : 12).map((one) => <Art key={one.id} seed={one.seed} />)}</div>;
  }
  const all = inside(item.id).filter((one) => !one.closed).map((one) => ({ one, bytes: bytesOf(one) }));
  const total = all.reduce((sum, { bytes }) => sum + bytes, 0);
  if (total === 0) return null;
  const top = all.toSorted((a, b) => b.bytes - a.bytes).slice(0, 4);
  return (
    <div className="look space" role="img" aria-label={`Largest: ${top.map(({ one, bytes }) => `${one.name}, ${size(bytes)}`).join('; ')}`}>
      {top.map(({ one, bytes }) => (
        <p key={one.id}>
          <b>{one.name}</b>
          <small>{size(bytes)}</small>
          <span><i style={{ width: `${Math.max(1, (bytes / total) * 100)}%` }} /></span>
        </p>
      ))}
    </div>
  );
}

/** Just enough Markdown to recognize a page. */
export function Words({ text, code = false }: { text: string; code?: boolean }) {
  if (code) return <pre>{text}</pre>;
  return text.split('\n').filter((line) => line.trim() && !line.startsWith('```')).slice(0, 14).map((line, i) => {
    if (line.startsWith('# ')) return <h4 key={i}>{line.slice(2)}</h4>;
    if (line.startsWith('## ')) return <h5 key={i}>{line.slice(3)}</h5>;
    if (line.startsWith('- ')) return <p key={i} className="point">{line.slice(2)}</p>;
    return <p key={i}>{line}</p>;
  });
}
