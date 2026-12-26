// Finds out who is here before the app opens. Without a connection it opens for
// whoever was here last, with what this device has.

import { type AboutServer, isOut, Unreachable, type Wire } from '@node-black/client';
import { Broken, Caught, type Host, keepColors, keptColors, Loading, PLAIN, Ui } from '@node-black/ui';
import { lazy, Suspense, useCallback, useEffect, useMemo, useState } from 'react';
import { App, type AppProps } from '../app.tsx';
import { go, nameTop, replace, takePages, toPath, useRoute } from '../route.ts';
import { readOpen } from '../open/address.ts';
import type { Auth } from './auth.ts';
import { Accept, ComeIn, First, SignIn } from './pages.tsx';

/** Whoever signs in has no use for it. */
const Opened = lazy(() => import('../open/opened.tsx').then((all) => ({ default: all.Opened })));

const LAST = 'last-here';
const last = {
  get: (): string | null => { try { return localStorage.getItem(LAST); } catch { return null; } },
  set: (id: string | null) => { try { if (id) localStorage.setItem(LAST, id); else localStorage.removeItem(LAST); } catch { /* a private window */ } },
};

/** What the organization is called, for the next time without a connection. */
const LAST_TOP = 'last-top';
const lastTop = {
  get: (): string => { try { return localStorage.getItem(LAST_TOP) ?? ''; } catch { return ''; } },
  set: (name: string | null) => { try { if (name) localStorage.setItem(LAST_TOP, name); else localStorage.removeItem(LAST_TOP); } catch { /* a private window */ } },
};

/** Whoever comes next must not see the colors of whoever was here. */
const others = (id: string | null) => { if (keptColors()?.who !== id) keepColors(null); };

type Here = { is: 'asking' } | { is: 'out'; why?: string; gone?: boolean } | { is: 'in'; me: string };

/** What goes on after signing in, for a page that somebody was sent to. */
const WHY: Readonly<Record<string, string>> = {
  connect: 'A program wants to be let in. Sign in to see which one, and to decide.',
  'let-in': 'A device beside you wants to sign in. Sign in here first, and then decide.',
};

type StartProps = Omit<AppProps, 'me' | 'onSignedOut'> & {
  auth: Auth;
  wire: Wire;
  /** The line to what a link for anybody shows. Left out where nobody opens one,
   * such as in an app for a phone. */
  linkWire?: (link: string) => Wire;
};

/** Around everything, for what breaks outside of a page. */
export const Start = (props: StartProps) => <Caught broken={(wrong, again) => <Broken wrong={wrong} again={again} />}><Whoever {...props} /></Caught>;

function Whoever({ linkWire, ...props }: StartProps) {
  useState(() => takePages(props.drivers.flatMap((one) => Object.keys(one.pages ?? {}))));
  const open = readOpen(useRoute());
  const link = open?.link;
  const wire = useMemo(() => (link === undefined ? undefined : linkWire?.(link)), [link, linkWire]);
  // Also for somebody who is signed in. They see what everybody sees who has it.
  if (open && wire) return <Suspense fallback={null}><Opened open={open} wire={wire} drivers={props.drivers} /></Suspense>;
  return <Account {...props} />;
}

function Account({ auth, ...props }: Omit<StartProps, 'linkWire'>) {
  const { wire } = props;
  const route = useRoute();
  const [here, setHere] = useState<Here>({ is: 'asking' });
  // Asked only when nobody is in, or a link brought somebody here.
  const [about, setAbout] = useState<AboutServer>();
  const look = useCallback(() => {
    wire.run('me', {}).then(({ user, top }) => {
      last.set(user.id);
      lastTop.set(top.name);
      nameTop(top.name);
      others(user.id);
      setHere({ is: 'in', me: user.id });
    }, (e: unknown) => {
      const known = last.get();
      if (isOut(e)) {
        others(null);
        lastTop.set(null);
        // Asked while nobody answered, it is not known yet.
        setAbout((it) => (it?.ways.length === 0 ? undefined : it));
        setHere({ is: 'out' });
      }
      else if (e instanceof Unreachable && known) {
        nameTop(lastTop.get());
        setHere({ is: 'in', me: known });
      }
      else if (e instanceof Unreachable) setHere({ is: 'out', why: 'The server cannot be reached right now.', gone: true });
      else setHere({ is: 'out', why: e instanceof Error ? e.message : String(e) });
    });
  }, [wire]);
  useEffect(look, [look]);
  // Whoever is still signed in there goes on by themselves once it answers.
  useEffect(() => {
    if (here.is !== 'out' || !here.gone) return;
    const again = setTimeout(look, 4_000);
    return () => clearTimeout(again);
  }, [here, look]);

  const page = route.is === 'page' ? route.page : '';
  const inside = (start: string) => (page.startsWith(start) ? page.slice(start.length) : null);
  const [code, own] = [inside('invite/'), inside('in/')];
  const needs = here.is === 'out' || own !== null;
  useEffect(() => {
    if (!needs || about) return;
    let wanted = true;
    // Without an answer the usual ways are shown, and each says what is wrong.
    auth.about().then((it) => { if (wanted) setAbout(it); }, () => { if (wanted) setAbout({ ways: [] }); });
    return () => { wanted = false; };
  }, [auth, needs, about]);
  const onIn = () => {
    if (code || own) go(toPath('/'));
    setAbout(undefined);
    look();
  };
  // Signing out, here or because somebody cut this browser off.
  const onOut = useCallback((why?: string) => {
    last.set(null);
    lastTop.set(null);
    others(null);
    setHere({ is: 'out', ...(why && { why }) });
  }, []);
  if (here.is === 'in' && code === null && own === null) return <App key={here.me} {...props} me={here.me} auth={auth} onSignedOut={onOut} />;
  return (
    // Somebody who came with a code or an invitation is nobody we know, whoever was
    // here before. Otherwise the page keeps what it was opened with, until it is
    // known who this is.
    <Ui host={FRONT} colors={here.is === 'asking' && code === null && own === null ? null : PLAIN} onWear={props.onWear}>
      {code !== null ? <Accept key={code} auth={auth} code={code} place={props.origin ?? location.origin} onIn={onIn} onBack={() => go(toPath('/'))} />
        : !about || here.is === 'asking' ? <Loading />
        : own !== null ? <ComeIn key={own} auth={auth} about={about} code={own} onIn={onIn} />
        : about.new ? <First onCode={(typed) => go(`/invite/${encodeURIComponent(typed)}`)} />
        : <SignIn auth={auth} about={about} onIn={onIn} why={here.is === 'out' ? here.why ?? WHY[page] : undefined} inApp={page === 'let-in' && !auth.outside && matchMedia('(pointer: coarse)').matches ? `nbk-main:${location.pathname}${location.search}` : undefined} />}
    </Ui>
  );
}

/** There are no people yet, and nowhere to go. */
const FRONT: Host = { go: replace, href: (to) => to, me: '', now: Date.now, device: 'this device', person: (id) => ({ id, name: id, is: 'person' }) };
