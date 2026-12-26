import { type ReactNode, useLayoutEffect } from 'react';
import './base.css';
import { type Colors, paint, PLAIN, type Worn } from './colors.ts';
import { useClearCorner } from './corner.ts';
import { DialogHost } from './dialog.tsx';
import { type Host, HostProvider } from './host.tsx';
import { MenuHost } from './menu.tsx';
import { SignHost } from './sign.tsx';
import { held } from './store.ts';
import { QuickHost } from './quick.tsx';
import { NoticeHost } from './tell.tsx';
import { wear } from './wear.ts';

const trying = held<Partial<Colors>>({});
/** Shows colors that nobody has decided on yet, such as while somebody drags one.
 * With nothing, the page is back to what was chosen. */
export const tryColors = (some: Partial<Colors> = {}): void => trying.set(() => some);

/** Goes around the whole app, once. Brings the colors, and the places where
 * menus, dialogs and notices appear. */
export function Ui({ host, colors = PLAIN, onWear, children }: {
  host: Host;
  /** What somebody chose. Null leaves the page as it is, while that is not known
   * yet. */
  colors?: Colors | null;
  /** For whoever draws around the page, such as the bars of a phone. */
  onWear?: ((worn: Worn) => void) | undefined;
  children: ReactNode;
}) {
  useClearCorner();
  const tried = trying.use();
  const key = colors && JSON.stringify({ ...colors, ...tried });
  // Before the first drawing, or somebody sees the other colors for a moment.
  useLayoutEffect(() => {
    if (key === null) return;
    const worn = paint(JSON.parse(key) as Colors);
    wear(worn);
    onWear?.(worn);
  }, [key, onWear]);
  return (
    <HostProvider host={host}>
      {children}
      <QuickHost />
      <DialogHost />
      <MenuHost />
      <SignHost />
      <NoticeHost />
    </HostProvider>
  );
}
