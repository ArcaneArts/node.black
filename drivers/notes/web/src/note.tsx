import type { KindScreen } from '@node-black/app';
import { NotePage } from './page.tsx';

/** A note that somebody opened in the tree. */
export default function NoteInTree({ node }: KindScreen) {
  return <NotePage key={node.ref} node={node} />;
}
