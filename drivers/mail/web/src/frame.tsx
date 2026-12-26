// Shows a message from a stranger where it can do no harm: no scripts, no
// forms, nothing loaded from anywhere but our own server.

import { Canvas } from '@node-black/ui';
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { frameOf, isRich, type Page } from './page.ts';

const COLORS = ['--text', '--muted', '--fill-2'];

/** The colors of the page around it, which a frame does not inherit. */
function useColors(): string {
  const [colors, setColors] = useState('');
  useEffect(() => {
    const read = () => {
      // `light-dark()` only turns into a color where it is used.
      const probe = document.body.appendChild(document.createElement('span'));
      const all = COLORS.map((name) => { probe.style.color = `var(${name})`; return `${name}:${getComputedStyle(probe).color}`; });
      probe.remove();
      setColors(`:root{${all.join(';')}}`);
    };
    read();
    const dark = matchMedia('(prefers-color-scheme: dark)');
    dark.addEventListener('change', read);
    const theme = new MutationObserver(read);
    theme.observe(document.documentElement, { attributes: true, attributeFilter: ['data-theme', 'style'] });
    return () => { dark.removeEventListener('change', read); theme.disconnect(); };
  }, []);
  return colors;
}

export function Framed({ page, label, address, outside = false }: { page: Page; label: string; address?: ((path: string) => string) | undefined; outside?: boolean }) {
  const colors = useColors();
  const [height, setHeight] = useState(0);
  const html = useMemo(() => frameOf(page, colors, address, outside), [page, colors, address, outside]);
  const stop = useRef<() => void>(undefined);
  // The frame has no scripts of its own, so we measure it from here.
  const measure = useCallback((frame: HTMLIFrameElement | null) => {
    stop.current?.();
    stop.current = undefined;
    if (!frame) return;
    const look = () => {
      const root = frame.contentDocument?.documentElement;
      const body = frame.contentDocument?.body;
      if (!root || !body) return;
      stop.current?.();
      // The margins of the first and the last paragraph are outside of the body.
      // What stands beside the flow, such as a picture that sticks out, is only in
      // its scroll height.
      const sized = new ResizeObserver(() => setHeight(Math.min(Math.max(Math.ceil(root.getBoundingClientRect().height), body.scrollHeight), 50_000)));
      sized.observe(root);
      sized.observe(body);
      stop.current = () => sized.disconnect();
    };
    frame.addEventListener('load', look);
    look();
  }, []);
  return (
    <Canvas reason="Shows a message with the looks its sender gave it, in a frame that can do nothing" label={label}>
      <iframe
        ref={measure} title={label} srcDoc={html} referrerPolicy="no-referrer"
        // Without scripts, "same origin" only lets us measure its height.
        sandbox="allow-same-origin allow-popups allow-popups-to-escape-sandbox"
        style={{ display: 'block', width: '100%', height: `${height}px`, border: 0, borderRadius: isRich(page) ? 'var(--round)' : 0 }}
      />
    </Canvas>
  );
}
