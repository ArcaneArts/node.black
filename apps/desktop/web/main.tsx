import { type Host, Ui } from '@node-black/ui';
import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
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

// The window is as high as what is in it, so it never opens half empty.
function fit() {
  const inside = document.querySelector('.nb-scroll');
  if (!inside) return;
  const last = [...inside.children].reduce((most, one) => Math.max(most, (one as HTMLElement).offsetTop + (one as HTMLElement).offsetHeight), 0);
  void wire.fits(Math.ceil(last) + 24);
}
const root = document.getElementById('root')!;
new MutationObserver(() => requestAnimationFrame(fit)).observe(root, { childList: true, subtree: true, characterData: true });

// Escape closes a menu first, if one is open.
addEventListener('keydown', (event) => {
  if (event.key === 'Escape' && !event.defaultPrevented && !document.querySelector('[role="menu"]')) void wire.close();
});

const [first, start] = await Promise.all([wire.tray(), wire.settings()]);
createRoot(root).render(
  <StrictMode>
    <Ui host={host}><TrayWindow wire={wire} first={first} start={start} /></Ui>
  </StrictMode>,
);
