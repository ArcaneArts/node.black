import { user } from '../data/people.ts';
import type { Item } from '../data/types.ts';
import { Faces, Where, whereLong } from './marks.tsx';
import { setSync, sharesOn } from './store.ts';

/** Where a thing is, and the switch that keeps it here. */
export function Keep({ item }: { item: Item }) {
  const always = item.sync === 'always';
  return (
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
  );
}

/** Everyone who has it. Opens sharing. */
export function Who({ item, onShare, here = [] }: { item: Item; onShare: (item: Item) => void; here?: string[] }) {
  const shares = sharesOn(item.id);
  const all = shares.map((one) => user(one.who).name);
  const names = all.length > 6 ? [...all.slice(0, 4), `${all.length - 4} others`] : all;
  return (
    <button type="button" className="who" onClick={() => onShare(item)}>
      <Faces ids={shares.map((one) => one.who)} size={26} here={here} />
      <span>{names.length > 0 ? new Intl.ListFormat('en').format(names) : 'Only its owner'}</span>
    </button>
  );
}
