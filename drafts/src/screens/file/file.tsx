import type { Item } from '../../data/types.ts';
import { Soon } from '../../shared/frame.tsx';

export function File({ item }: { item: Item }) {
  return <Soon what={item.name} />;
}
