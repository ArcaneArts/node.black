import type { Item } from '../../data/types.ts';
import { Soon } from '../../shared/frame.tsx';

export function User({ item }: { item: Item }) {
  return <Soon what={item.name} />;
}
