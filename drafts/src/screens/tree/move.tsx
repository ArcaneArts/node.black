import { ChevronRight } from 'lucide-react';
import { useState } from 'react';
import type { Item } from '../../data/types.ts';
import { above, get, inside, move, opensAsFolder, pathOf } from '../../shared/store.ts';
import { KindIcon } from '../../shared/marks.tsx';
import { Overlay } from '../../shared/overlay.tsx';
import { say } from '../../shared/toast.tsx';

/** Why something cannot go here, or null if it can. */
function why(item: Item, to: Item): string | null {
  if (to.closed) return 'No access';
  if (to.id === item.parent) return 'It is here now';
  if (to.id === item.id) return 'Moving this';
  if (above(to.id).some((one) => one.id === item.id)) return 'Cannot go inside itself';
  if (to.kind !== 'folder') return opensAsFolder(to) ? 'Not a folder' : 'A file';
  if (to.id === 'users') return 'Only holds people';
  if (inside(to.id).some((one) => one.name === item.name)) return 'Has one with this name';
  return null;
}

/** Picks a folder. Places that do not fit stay visible with the reason, so
 * nobody wonders where their folder went. */
export function Move({ item, onClose }: { item: Item | null; onClose: () => void }) {
  return (
    <Overlay title={item ? `Move ${item.name}` : ''} lead={item && <KindIcon item={item} />} open={item !== null} onClose={onClose}>
      {item && <Places item={item} onClose={onClose} />}
    </Overlay>
  );
}

const canEnter = (item: Item, to: Item) => to.kind === 'folder' && !to.closed && to.id !== item.id;

function Places({ item, onClose }: { item: Item; onClose: () => void }) {
  const [at, setAt] = useState(item.parent ?? 'root');
  const place = get(at);
  const not = why(item, place);
  return (
    <>
      <div className="path small">
        {above(at).map((one, i, all) => (
          <span key={one.id} className="path-part">
            <button type="button" className="quiet" aria-current={i === all.length - 1 ? 'true' : undefined} onClick={() => setAt(one.id)}>{one.name}</button>
            {i < all.length - 1 && <i aria-hidden>/</i>}
          </span>
        ))}
      </div>
      <div className="pick-list" role="list">
        {inside(at).filter((one) => one.kind !== 'person' && one.kind !== 'avatar').toSorted((a, b) => Number(canEnter(item, b)) - Number(canEnter(item, a))).slice(0, 60).map((one) => {
          const reason = why(item, one);
          const enter = canEnter(item, one);
          return (
            <button key={one.id} type="button" className="pick" disabled={!enter} onClick={() => setAt(one.id)}>
              <KindIcon item={one} />
              <span>{one.name}</span>
              {reason && <small>{reason}</small>}
              {enter && <ChevronRight size={16} aria-hidden />}
            </button>
          );
        })}
        {inside(at).length === 0 && <p className="muted">Nothing in here yet</p>}
      </div>
      <footer>
        {not && <span className="muted">{not}</span>}
        <button type="button" className="button" onClick={onClose}>Cancel</button>
        <button
          type="button"
          className="button main"
          disabled={not !== null}
          onClick={() => {
            const from = item.parent ?? 'root';
            move(item.id, at);
            onClose();
            say(`${item.name} is now in ${pathOf(at)}`, () => move(item.id, from));
          }}
        >
          Move here
        </button>
      </footer>
    </>
  );
}
