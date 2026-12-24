import { type ReactNode, useEffect } from 'react';
import './base.css';
import { DialogHost } from './dialog.tsx';
import { type Host, HostProvider } from './host.tsx';
import { MenuHost } from './menu.tsx';
import { SignHost } from './sign.tsx';
import { NoticeHost } from './tell.tsx';

export type Theme = 'system' | 'light' | 'dark';

/** Goes around the whole app, once. Brings the theme, and the places where
 * menus, dialogs and notices appear. */
export function Ui({ host, theme = 'system', children }: { host: Host; theme?: Theme; children: ReactNode }) {
  useEffect(() => {
    document.documentElement.dataset.theme = theme;
  }, [theme]);
  return (
    <HostProvider host={host}>
      {children}
      <DialogHost />
      <MenuHost />
      <SignHost />
      <NoticeHost />
    </HostProvider>
  );
}
