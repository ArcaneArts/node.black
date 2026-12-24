import { Phone, Start } from './start.tsx';
import type { Item } from './data/types.ts';
import { Frame, Soon } from './shared/frame.tsx';
import { href, replace, usePlace } from './shared/router.ts';
import { atPath, opensAsFolder, useStore } from './shared/store.ts';
import { Toasts } from './shared/toast.tsx';
import { File } from './screens/file/file.tsx';
import { Sharing } from './screens/sharing/sharing.tsx';
import { Tree } from './screens/tree/tree.tsx';
import { User } from './screens/user/user.tsx';

export function App() {
  useStore();
  const { path, shows } = usePlace();
  if (path === '/_') return <Start />;
  if (path === '/_/phone') return <Phone />;
  const item = atPath(path);
  // `?share` is about this page, and `?share=/some/path` about something on it.
  const shared = shows.has('share') ? atPath(shows.get('share') || path) : undefined;
  return (
    <>
      <Frame>
        {path === '/_/soon' ? <Soon what={shows.get('what') ?? 'This'} /> : item ? <Screen key={item.id} item={item} files={shows.has('files')} /> : <Soon what={`Nothing at ${path}`} />}
      </Frame>
      {shared && <Sharing item={shared} onClose={() => replace(href(path, without(shows, 'share')))} />}
      <Toasts />
    </>
  );
}

/** The address says which thing, and the thing says which screen. */
function Screen({ item, files }: { item: Item; files: boolean }) {
  // A user is an account and also a folder. `?files` is the folder.
  if (opensAsFolder(item) || files) return <Tree item={item} />;
  if (item.kind === 'person' || item.kind === 'avatar') return <User item={item} />;
  return <File item={item} />;
}

function without(shows: URLSearchParams, name: string): string {
  const rest = new URLSearchParams(shows);
  rest.delete(name);
  return rest.toString();
}
