// Finds out who is here before the app opens. Without a connection it opens for
// whoever was here last, with what this device has.

import { isOut, Unreachable, type Wire } from '@node-black/client';
import { type Host, keepColors, keptColors, Loading, PLAIN, Ui } from '@node-black/ui';
import { useCallback, useEffect, useState } from 'react';
import { App, type AppProps } from '../app.tsx';
import { go, replace, toPath, useRoute } from '../route.ts';
import type { Auth } from './auth.ts';
import { Accept, SignIn } from './pages.tsx';

const LAST = 'last-here';
const last = {
  get: (): string | null => { try { return localStorage.getItem(LAST); } catch { return null; } },
  set: (id: string | null) => { try { if (id) localStorage.setItem(LAST, id); else localStorage.removeItem(LAST); } catch { /* a private window */ } },
};

/** Whoever comes next must not see the colors of whoever was here. */
const others = (id: string | null) => { if (keptColors()?.who !== id) keepColors(null); };

type Here = { is: 'asking' } | { is: 'out'; why?: string } | { is: 'in'; me: string };

export function Start({ auth, ...props }: Omit<AppProps, 'me' | 'onSignedOut'> & { auth: Auth; wire: Wire }) {
  const { wire } = props;
  const route = useRoute();
  const [here, setHere] = useState<Here>({ is: 'asking' });
  const look = useCallback(() => {
    wire.run('me', {}).then(({ user }) => {
      last.set(user.id);
      others(user.id);
      setHere({ is: 'in', me: user.id });
    }, (e: unknown) => {
      const known = last.get();
      if (isOut(e)) {
        others(null);
        setHere({ is: 'out' });
      }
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
    others(null);
    setHere({ is: 'out', ...(why && { why }) });
  }, []);
  if (here.is === 'in' && !code) return <App key={here.me} {...props} me={here.me} auth={auth} onSignedOut={onOut} />;
  return (
    // Before anybody knows who this is, the page keeps what it was opened with.
    <Ui host={FRONT} colors={here.is === 'asking' ? null : PLAIN} onWear={props.onWear}>
      {code ? <Accept auth={auth} code={code} onIn={onIn} /> : here.is === 'out' ? <SignIn auth={auth} onIn={onIn} why={here.why ?? (route.is === 'page' && route.page === 'connect' ? 'A program wants to use your account. Sign in to see which one, and to decide.' : undefined)} /> : <Loading />}
    </Ui>
  );
}

/** There are no people yet, and nowhere to go. */
const FRONT: Host = { go: replace, href: (to) => to, me: '', now: Date.now, device: 'this device', person: (id) => ({ id, name: id, is: 'person' }) };
