// Finds out who is here before the app opens. Without a connection it opens for
// whoever was here last, with what this device has.

import { isOut, Unreachable, type Wire } from '@node-black/client';
import { type Host, Loading, type Theme, Ui } from '@node-black/ui';
import { lazy, Suspense, useCallback, useEffect, useMemo, useState } from 'react';
import { App, type AppProps } from '../app.tsx';
import { go, replace, toPath, useRoute } from '../route.ts';
import { readOpen } from '../open/address.ts';
import type { Auth } from './auth.ts';
import { Accept, SignIn } from './pages.tsx';

/** Whoever signs in has no use for it. */
const Opened = lazy(() => import('../open/opened.tsx').then((all) => ({ default: all.Opened })));

const LAST = 'last-here';
const last = {
  get: (): string | null => { try { return localStorage.getItem(LAST); } catch { return null; } },
  set: (id: string | null) => { try { if (id) localStorage.setItem(LAST, id); else localStorage.removeItem(LAST); } catch { /* a private window */ } },
};

type Here = { is: 'asking' } | { is: 'out'; why?: string } | { is: 'in'; me: string };

type StartProps = Omit<AppProps, 'me' | 'onSignedOut'> & {
  auth: Auth;
  wire: Wire;
  theme?: Theme;
  /** The line to what a link for anybody shows. Left out where nobody opens one,
   * such as in an app for a phone. */
  linkWire?: (link: string) => Wire;
};

export function Start({ linkWire, ...props }: StartProps) {
  const open = readOpen(useRoute());
  const link = open?.link;
  const wire = useMemo(() => (link === undefined ? undefined : linkWire?.(link)), [link, linkWire]);
  // Also for somebody who is signed in. They see what everybody sees who has it.
  if (open && wire) return <Suspense fallback={null}><Opened open={open} wire={wire} drivers={props.drivers} {...(props.theme && { theme: props.theme })} /></Suspense>;
  return <Account {...props} />;
}

function Account({ auth, theme = 'system', ...props }: Omit<StartProps, 'linkWire'>) {
  const { wire } = props;
  const route = useRoute();
  const [here, setHere] = useState<Here>({ is: 'asking' });
  const look = useCallback(() => {
    wire.run('me', {}).then(({ user }) => {
      last.set(user.id);
      setHere({ is: 'in', me: user.id });
    }, (e: unknown) => {
      const known = last.get();
      if (isOut(e)) setHere({ is: 'out' });
      else if (e instanceof Unreachable && known) setHere({ is: 'in', me: known });
      else setHere({ is: 'out', why: e instanceof Unreachable ? 'The server cannot be reached right now.' : e instanceof Error ? e.message : String(e) });
    });
  }, [wire]);
  useEffect(look, [look]);

  const code = route.is === 'page' && route.page.startsWith('invite/') ? route.page.slice('invite/'.length) : null;
  const onIn = () => {
    if (code) go(toPath('/'));
    look();
  };
  // Signing out, here or because somebody cut this browser off.
  const onOut = useCallback((why?: string) => {
    last.set(null);
    setHere({ is: 'out', ...(why && { why }) });
  }, []);
  if (here.is === 'in' && !code) return <App key={here.me} {...props} theme={theme} me={here.me} auth={auth} onSignedOut={onOut} />;
  return (
    <Ui host={FRONT} theme={theme}>
      {code ? <Accept auth={auth} code={code} onIn={onIn} /> : here.is === 'out' ? <SignIn auth={auth} onIn={onIn} why={here.why ?? (route.is === 'page' && route.page === 'connect' ? 'A program wants to use your account. Sign in to see which one, and to decide.' : undefined)} /> : <Loading />}
    </Ui>
  );
}

/** There are no people yet, and nowhere to go. */
const FRONT: Host = { go: replace, href: (to) => to, me: '', now: Date.now, device: 'this device', person: (id) => ({ id, name: id, is: 'person' }) };
