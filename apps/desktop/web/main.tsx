import { type Host, Ui } from '@node-black/ui';
import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import './tray.css';
import { TrayWindow } from './tray.tsx';
import { connect } from './wire.ts';

const wire = await connect();
const mac = navigator.userAgent.includes('Mac');
const host: Host = {
  now: Date.now,
  // Nothing in here leads anywhere. What opens something asks Rust to do it.
  go: () => {},
  href: (to) => to,
  person: (id) => ({ id, name: id, is: 'person' }),
  me: '',
  device: mac ? 'this Mac' : 'this computer',
};

/** What `tray.css` leaves under the last line. */
const ROOM = 20;
// The window is as high as what is in it, so it never opens half empty.
function fit() {
  const inside = document.querySelector('.nb-scroll');
  if (!inside) return;
  const last = [...inside.children].reduce((most, one) => Math.max(most, (one as HTMLElement).offsetTop + (one as HTMLElement).offsetHeight), parseFloat(getComputedStyle(inside).paddingTop));
  void wire.fits(Math.ceil(last) + ROOM);
}
const root = document.getElementById('root')!;
new MutationObserver(() => requestAnimationFrame(fit)).observe(root, { childList: true, subtree: true, characterData: true });

// A Mac hands the focus to the first button whenever the window opens, and draws a ring around it.
// The first Tab still goes there.
addEventListener('focus', () => requestAnimationFrame(() => (document.activeElement as HTMLElement | null)?.blur()));

// Escape closes a menu first, if one is open.
addEventListener('keydown', (event) => {
  if (event.key === 'Escape' && !event.defaultPrevented && !document.querySelector('[role="menu"]')) void wire.close();
});

const [first, start] = await Promise.all([wire.tray(), wire.settings()]);
createRoot(root).render(
  <StrictMode>
    <Ui host={host} colors={null}><TrayWindow wire={wire} first={first} start={start} /></Ui>
  </StrictMode>,
);
