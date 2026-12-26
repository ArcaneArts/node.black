// The pages of a PDF where the browser does not show them itself, which is on
// phones and tablets. Two fingers or two taps make them larger.

import { Canvas, Loading } from '@node-black/ui';
import { type PDFDocumentProxy, type PDFPageProxy, TextLayer } from 'pdfjs-dist';
import { type ReactNode, useEffect, useLayoutEffect, useRef, useState } from 'react';
import './pages.css';
import { openPdf } from './pdf.ts';
import { type Link, linksOf } from './pdf-links.ts';
import { whyNot } from './reading.tsx';
import './whole.css';

const LARGEST = 5;
/** How many points a canvas may have. Safari on a phone draws none above 16
 * million, and several are there at once. */
const POINTS = 6_000_000;

export default function Pages({ src, name, not, at = 1 }: {
  src: string;
  name: string;
  not: (why: string) => ReactNode;
  /** The page somebody came for, such as from a search. */
  at?: number;
}) {
  const [file, setFile] = useState<PDFDocumentProxy | null>(null);
  const [size, setSize] = useState<Size>({ width: 210, height: 297 });
  const [wrong, setWrong] = useState<unknown>(null);
  useEffect(() => {
    const opening = openPdf(src);
    let here = true;
    opening.promise.then(async (it) => {
      // Most files have pages of one size. The others change when they are seen.
      const { width, height } = (await it.getPage(1)).getViewport({ scale: 1 });
      if (here) { setSize({ width, height }); setFile(it); }
    }).catch((e: unknown) => { if (here) setWrong(e); });
    return () => {
      here = false;
      // Whatever was still being read ends with it, and nobody waits for that.
      opening.destroy().catch(() => {});
    };
  }, [src]);
  if (wrong) return not(whyNot(wrong));
  if (!file) return <Loading />;
  return (
    <Canvas reason="The pages of a PDF, which phones do not show themselves" label={name} tall>
      <Sheets file={file} size={size} name={name} from={at} />
    </Canvas>
  );
}

export interface Size { width: number; height: number }

// inside a canvas: all pages, and how large they are
function Sheets({ file, size, name, from }: { file: PDFDocumentProxy; size: Size; name: string; from: number }) {
  const box = useRef<HTMLDivElement>(null);
  const inner = useRef<HTMLDivElement>(null);
  const [zoom, setZoom] = useState(1);
  const [wide, setWide] = useState(0);
  const [at, setAt] = useState(1);
  /** The point that stays where it is while the pages grow: where it is in them,
   * and where on the screen. */
  const held = useRef<{ x: number; y: number; left: number; top: number } | null>(null);

  useLayoutEffect(() => {
    const it = box.current;
    if (!it) return;
    // Without the margin that a wide window has beside them.
    const watch = new ResizeObserver(([one]) => setWide(Math.round(one?.contentRect.width ?? it.clientWidth)));
    watch.observe(it);
    return () => watch.disconnect();
  }, []);

  useLayoutEffect(() => {
    const [it, all, keep] = [box.current, inner.current, held.current];
    if (!it || !all || !keep) return;
    it.scrollLeft = keep.x * all.offsetWidth - keep.left + all.offsetLeft;
    it.scrollTop = keep.y * all.offsetHeight - keep.top;
  }, [zoom]);

  useEffect(() => {
    const it = box.current;
    if (!it) return;
    let now = 1;
    let pinch: { far: number; from: number } | null = null;
    let tapped = { at: 0, x: 0, y: 0 };
    const to = (next: number, x: number, y: number) => {
      const all = inner.current;
      if (!all) return;
      const edge = it.getBoundingClientRect();
      const [left, top] = [x - edge.left, y - edge.top];
      held.current = { x: (it.scrollLeft + left - all.offsetLeft) / all.offsetWidth, y: (it.scrollTop + top) / all.offsetHeight, left, top };
      now = Math.min(LARGEST, Math.max(1, next));
      setZoom(now);
    };
    const two = ({ touches: [a, b] }: TouchEvent) => (a && b ? { far: Math.hypot(a.clientX - b.clientX, a.clientY - b.clientY), x: (a.clientX + b.clientX) / 2, y: (a.clientY + b.clientY) / 2 } : null);
    const start = (e: TouchEvent) => {
      const both = two(e);
      if (both) pinch = { far: both.far, from: now };
    };
    const move = (e: TouchEvent) => {
      const both = two(e);
      if (!both || !pinch) return;
      e.preventDefault();
      to((pinch.from * both.far) / pinch.far, both.x, both.y);
    };
    const end = (e: TouchEvent) => {
      const one = e.changedTouches[0];
      if (pinch) {
        if (e.touches.length < 2) pinch = null;
        tapped = { at: 0, x: 0, y: 0 };
        return;
      }
      if (!one || e.touches.length > 0) return;
      const again = e.timeStamp - tapped.at < 300 && Math.hypot(one.clientX - tapped.x, one.clientY - tapped.y) < 24;
      tapped = again ? { at: 0, x: 0, y: 0 } : { at: e.timeStamp, x: one.clientX, y: one.clientY };
      if (!again) return;
      e.preventDefault();
      to(now > 1.1 ? 1 : 2.4, one.clientX, one.clientY);
    };
    // Two fingers on a trackpad.
    const wheel = (e: WheelEvent) => {
      if (!e.ctrlKey) return;
      e.preventDefault();
      to(now * Math.exp(-e.deltaY / 100), e.clientX, e.clientY);
    };
    it.addEventListener('touchstart', start, { passive: true });
    it.addEventListener('touchmove', move, { passive: false });
    it.addEventListener('touchend', end, { passive: false });
    it.addEventListener('wheel', wheel, { passive: false });
    return () => {
      it.removeEventListener('touchstart', start);
      it.removeEventListener('touchmove', move);
      it.removeEventListener('touchend', end);
      it.removeEventListener('wheel', wheel);
    };
  }, []);

  const look = () => {
    const it = box.current;
    if (!it) return;
    const middle = it.getBoundingClientRect().top + it.clientHeight / 2;
    const pages = [...(inner.current?.children ?? [])];
    const last = pages.findLastIndex((one) => one.getBoundingClientRect().top <= middle);
    const over = it.scrollTop + it.clientHeight > it.scrollHeight - 8;
    setAt(over ? pages.length : Math.max(1, last + 1));
  };
  const go = (page: number) => inner.current?.children[page - 1]?.scrollIntoView({ block: 'start' });

  // Again when another result of the same search is chosen.
  const ready = wide > 0;
  useLayoutEffect(() => { if (ready && from > 1) go(from); }, [ready, from]);

  return (
    <div className="pag fil-whole">
      <div ref={box} className="pag-all" tabIndex={0} aria-label={name} onScroll={look}>
        <div ref={inner} className="pag-in" style={{ width: `${zoom * 100}%` }}>
          {ready && Array.from({ length: file.numPages }, (_, i) => <Sheet key={i} file={file} number={i + 1} size={size} wide={wide * zoom} onGo={go} />)}
        </div>
      </div>
      {file.numPages > 1 && <span className="pag-at nb-glass" aria-live="polite">{at} of {file.numPages}</span>}
    </div>
  );
}

// inside a canvas: one page, drawn while it is near the screen
export function Sheet({ file, number, size: usual, wide, onGo }: { file: PDFDocumentProxy; number: number; size: Size; wide: number; onGo: (page: number) => void }) {
  const box = useRef<HTMLDivElement>(null);
  const words = useRef<HTMLDivElement>(null);
  const [near, setNear] = useState(false);
  const [page, setPage] = useState<PDFPageProxy | null>(null);
  const [size, setSize] = useState(usual);
  const [links, setLinks] = useState<readonly Link[]>([]);

  useEffect(() => {
    if (!box.current) return;
    const watch = new IntersectionObserver(([one]) => setNear(one?.isIntersecting ?? false), { rootMargin: '100% 0%' });
    watch.observe(box.current);
    return () => watch.disconnect();
  }, []);

  useEffect(() => {
    if (!near || page) return;
    let here = true;
    file.getPage(number).then(async (it) => {
      const { width, height } = it.getViewport({ scale: 1 });
      if (!here) return;
      setSize({ width, height });
      setPage(it);
      const found = await linksOf(file, it);
      if (here) setLinks(found);
    }).catch(() => {});
    return () => { here = false; };
  }, [near, page, file, number]);

  // It is drawn again a moment after it has another size, as sharp as the screen.
  useEffect(() => {
    const it = box.current;
    if (!near || !page || !it) return;
    const all = page.getViewport({ scale: wide / size.width });
    const fine = Math.min(devicePixelRatio, Math.sqrt(POINTS / (all.width * all.height)));
    const canvas = document.createElement('canvas');
    canvas.width = Math.floor(all.width * fine);
    canvas.height = Math.floor(all.height * fine);
    let drawing: ReturnType<PDFPageProxy['render']> | undefined;
    const timer = setTimeout(() => {
      drawing = page.render({ canvas, viewport: page.getViewport({ scale: (wide / size.width) * fine }) });
      drawing.promise.then(() => {
        // The old one stays until the new one is done.
        it.querySelector('canvas')?.remove();
        it.prepend(canvas);
      }, () => {});
    }, it.querySelector('canvas') ? 180 : 0);
    return () => {
      clearTimeout(timer);
      drawing?.cancel();
    };
  }, [near, page, wide, size]);

  useEffect(() => {
    const it = words.current;
    if (!near || !page || !it) return;
    const layer = new TextLayer({ textContentSource: page.streamTextContent(), container: it, viewport: page.getViewport({ scale: 1 }) });
    layer.render().catch(() => {});
    return () => {
      layer.cancel();
      it.replaceChildren();
    };
  }, [near, page]);

  // Far away it gives its memory back.
  useEffect(() => {
    if (near) return;
    box.current?.querySelector('canvas')?.remove();
    page?.cleanup();
  }, [near, page]);

  const scale = wide / size.width;
  return (
    <div ref={box} className="pag-page" role="group" aria-label={`Page ${number}`} style={{ height: size.height * scale, '--total-scale-factor': scale }}>
      <div ref={words} className="pag-words" />
      {links.map(({ to, ...place }, i) => {
        const style = Object.fromEntries(Object.entries(place).map(([key, part]) => [key, part * scale]));
        return typeof to === 'string'
          ? <a key={i} href={to} target="_blank" rel="noreferrer noopener" aria-label={to} style={style} />
          : <a key={i} href={`#page-${to.page}`} aria-label={`Page ${to.page}`} style={style} onClick={(e) => { e.preventDefault(); onGo(to.page); }} />;
      })}
    </div>
  );
}
