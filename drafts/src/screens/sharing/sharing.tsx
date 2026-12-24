import type { Item } from '../../data/types.ts';
import { Overlay } from '../../shared/overlay.tsx';

/** Opens over whatever is being shared, from `?share` in the address. */
export function Sharing({ item, onClose }: { item: Item; onClose: () => void }) {
  return (
    <Overlay title={`Share ${item.name}`} open onClose={onClose}>
      <p className="muted">This has not been drawn yet.</p>
    </Overlay>
  );
}
