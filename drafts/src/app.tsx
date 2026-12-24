import { useEffect, useRef } from 'react';
import { Phone, Start } from './start.tsx';
import type { Item } from './data/types.ts';
import { Frame, Soon } from './shared/frame.tsx';
import { href, replace, usePlace } from './shared/router.ts';
import { atPath, opensAsFolder, pathOf, useStore } from './shared/store.ts';
import { Toasts } from './shared/toast.tsx';
import { File } from './screens/file/file.tsx';
import { Sharing } from './screens/sharing/sharing.tsx';
import { Tree } from './screens/tree/tree.tsx';
import { User } from './screens/user/user.tsx';

export function App() {
  useStore();
  const { path, shows } = usePlace();
  // Renaming or moving the thing on screen moves the address with it.
  const last = useRef<{ path: string; id: string }>(undefined);
  const found = atPath(path);
  const now = !found && last.current?.path === path ? pathOf(last.current.id) : path;
  const item = found ?? atPath(now);
  if (item) last.current = { path: now, id: item.id };
  useEffect(() => {
    if (now !== path && item) replace(href(now, shows.toString()));
  });
  if (path === '/_') return <Start />;
  if (path === '/_/phone') return <Phone />;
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
