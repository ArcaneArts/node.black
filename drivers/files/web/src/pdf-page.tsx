// One page of a PDF in the middle of a text. The arrows go through the others.

import type { OfNode } from '@node-black/app';
import { Act, Canvas, Embed, Loading, Text } from '@node-black/ui';
import { ChevronLeft, ChevronRight } from 'lucide-react';
import type { PDFDocumentProxy } from 'pdfjs-dist';
import { useEffect, useLayoutEffect, useRef, useState } from 'react';
import { Sheet, type Size } from './pages.tsx';
import { openPdf } from './pdf.ts';
import { whyNot } from './reading.tsx';

const A4: Size = { width: 210, height: 297 };

export default function PdfPage({ of, src, at }: { of: OfNode; src: string; at: number }) {
  const [file, setFile] = useState<PDFDocumentProxy | null>(null);
  const [size, setSize] = useState(A4);
  const [wrong, setWrong] = useState<unknown>(null);
  const [turned, setTurned] = useState<{ from: number; to: number } | null>(null);
  const last = file?.numPages ?? 1;
  // Pages can be taken out of a file after somebody pointed at one.
  const wanted = Math.min(last, Math.max(1, Number.isFinite(at) ? at : 1));
  const page = turned?.from === at ? turned.to : wanted;
  useEffect(() => {
    const opening = openPdf(src);
    let here = true;
    opening.promise.then(async (it) => {
      const { width, height } = (await it.getPage(Math.min(it.numPages, Math.max(1, Number.isFinite(at) ? at : 1)))).getViewport({ scale: 1 });
      if (here) { setSize({ width, height }); setFile(it); }
    }).catch((e: unknown) => { if (here) setWrong(e); });
    return () => {
      here = false;
      setFile(null);
      opening.destroy().catch(() => {});
    };
  }, [src]);
  const go = (to: number) => setTurned({ from: at, to });
  return (
    <Embed
      {...of} note={file ? `page ${page} of ${last}` : undefined}
      end={last > 1 && (
        <>
          <Act quiet do={{ label: 'Page before', icon: ChevronLeft, not: () => (page <= 1 ? 'This is the first page' : undefined), does: () => go(page - 1) }} />
          <Act quiet do={{ label: 'Next page', icon: ChevronRight, not: () => (page >= last ? 'This is the last page' : undefined), does: () => go(page + 1) }} />
        </>
      )}
    >
      {wrong ? <Text quiet>{whyNot(wrong)}</Text> : !file ? <Loading as="page" /> : <Canvas reason="A page of a PDF" label={`Page ${page}`}><Wide key={page} file={file} number={page} size={size} onGo={go} /></Canvas>}
    </Embed>
  );
}

// inside a canvas: a page as wide as there is room
function Wide({ file, number, size, onGo }: { file: PDFDocumentProxy; number: number; size: Size; onGo: (page: number) => void }) {
  const box = useRef<HTMLDivElement>(null);
  const [wide, setWide] = useState(0);
  useLayoutEffect(() => {
    if (!box.current) return;
    const watch = new ResizeObserver(([one]) => setWide(Math.floor(one?.contentRect.width ?? 0)));
    watch.observe(box.current);
    return () => watch.disconnect();
  }, []);
  // Its room is there before it is drawn.
  return <div ref={box} style={{ minHeight: wide * (size.height / size.width) }}>{wide > 0 && <Sheet file={file} number={number} size={size} wide={wide} onGo={onGo} />}</div>;
}
