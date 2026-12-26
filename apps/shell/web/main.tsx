// The page of every app. Rust says which app it is and which server it belongs to.

import { type AppProps, bringAhead, browserTab, go, replace, Start } from '@node-black/app';
import { beDiscreet, closeMenu, openCommandBar, say, type Worn } from '@node-black/ui';
import { convertFileSrc, invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { StrictMode, useEffect, useMemo, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { DRIVERS } from '../../web/src/drivers.ts';
import { closeOnBack, swipeBack } from './back.ts';
import { First, isFirst } from './first.tsx';
import { heldDevice } from './held.ts';
import { type About, about, isPhone, onArrived, phone } from './phone.ts';
import { afterSignIn, keepShared } from './shared.tsx';
import { Address, type Found, type Place, placeNow, shellAuth } from './start.tsx';
import { shellWire } from './wire.ts';

const here = await about();
document.title = here.name;
// A phone has no console to look at. In builds for ourselves, what goes wrong is in its log.
if (here.debug) {
  const said = (what: string, e: unknown) => void invoke('said', { line: `page: ${what} ${e instanceof Error ? `${e.message}\n${e.stack}` : String(e)}` });
  addEventListener('error', (e) => said('error', e.error ?? e.message));
  addEventListener('unhandledrejection', (e) => said('nobody caught', e.reason));
}
if (here.system === 'ios') swipeBack();
if (here.system === 'android') closeOnBack();
const wire = shellWire();
await onArrived(here, ({ link, shared }) => {
  void keepShared(wire, shared);
  const ours = here.debug && /^\/(try|lists)(\?.*)?$/.exec(link ?? '');
  if (ours) location.href = `/${ours[1]}.html${ours[2] ?? ''}`;
  else if (here.debug && link === '/dev') location.href = convertFileSrc('', 'nbk-dev');
  else if (link === '/?search') openCommandBar();
  else if (link) void follow(link);
});

/** Links lead somewhere on our server, and nowhere else. */
async function follow(link: string) {
  // It is about the page from before.
  closeMenu();
  if (link.startsWith('/')) return go(link);
  const [to, ours] = [new URL(link), await placeNow()];
  if (ours && new URL(ours.address).host === to.host) go(to.pathname + to.search);
  else say(`That link is for another server, ${to.host}`);
}

/** Only the app with everything in it, on a computer, has the engine and folders on the disk. */
const hasFolders = !isPhone(here) && !here.only;
const device = hasFolders ? heldDevice({ disk: true }) : browserTab();

void afterSignIn(wire);

/** What the phone draws itself: its bars, and whatever is there before the page. */
const onWear = (worn: Worn) => { if (isPhone(here)) void phone.look(worn).catch(() => {}); };

/** What only a phone has: the other apps beside this one, its notices, and the
 * number on the icon. */
function onPhone(here: About, origin: string): Pick<AppProps, 'leads' | 'tells' | 'onWaiting'> {
  if (!isPhone(here)) return {};
  // Passwords are gone from the clipboard after a minute, and an open vault is in no
  // picture of the screen.
  beDiscreet({ copy: phone.copySecret, cover: (on) => void phone.cover(on).catch(() => {}) });
  return {
    tells: { may: phone.mayTell, ask: phone.askToTell },
    ...(here.only && {
      // It names the server, because the other app may belong to another one.
      leads: async (app: string | undefined, address: string) => {
        for (const one of new Set([app ?? 'main', 'main'])) if (await phone.leave(`nbk-${one}:${origin}${address}`)) return true;
        return false;
      },
      onWaiting: (count: number) => void phone.badge(count),
    }),
  };
}

/** Where somebody goes on, after an invitation or a link that signs them in. */
const after = ({ invite, code }: Found) => (invite ? `/invite/${encodeURIComponent(invite)}` : code ? `/in/${encodeURIComponent(code)}` : '/');

function Shell({ about, last, asks }: { about: About; last: Awaited<ReturnType<typeof placeNow>>; asks: boolean }) {
  // Without anybody signed in it begins at the address, so a wrong one is never for good.
  const [place, setPlace] = useState<Place | null>(last?.signed_in ? last : null);
  // What is filled in when somebody has to say it again.
  const [was, setWas] = useState(last?.address);
  const [first, setFirst] = useState(asks);
  const auth = useMemo(() => ({ ...shellAuth(), elsewhere: () => setPlace(null) }), []);
  useEffect(() => {
    if (!hasFolders) return;
    const stops = [listen('signed-in', () => void isFirst().then(setFirst)), listen('signed-out', () => setFirst(false))];
    return () => { for (const stop of stops) void stop.then((it) => it()); };
  }, []);
  const around = useMemo(() => (place ? onPhone(about, new URL(place.address).origin) : {}), [about, place]);
  if (!place) return <Address app={about.name} device={device.name} last={was} onFound={(found) => { replace(after(found)); setWas(found.address); setPlace(found); }} />;
  if (first) return <First wire={wire} device={device.name} onDone={() => setFirst(false)} />;
  // Links that somebody copies or sends lead to the server, and not into this app.
  const origin = new URL(place.address).origin;
  const share = isPhone(about) ? (what: { text?: string; url?: string }) => void phone.share(what).catch(() => {}) : null;
  return <Start key={place.address} wire={wire} auth={auth} device={device} origin={origin} share={share} onWear={onWear} drivers={DRIVERS} {...(about.only ? { only: about.only } : {})} {...around} titlebar={about.system === 'macos' ? 'mac' : 'browser'} />;
}

void bringAhead(DRIVERS);
const root = document.getElementById('root');
if (root) createRoot(root).render(<StrictMode><Shell about={here} last={await placeNow()} asks={hasFolders && (await isFirst())} /></StrictMode>);
