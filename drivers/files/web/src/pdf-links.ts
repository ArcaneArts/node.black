import type { PDFDocumentProxy, PDFPageProxy } from 'pdfjs-dist';

/** Where on a page something can be pressed, and where that leads. */
export interface Link { left: number; top: number; width: number; height: number; to: string | { page: number } }

/** Links to the web and to other pages. Anything else a PDF would like to do is
 * left out. */
export async function linksOf(file: Pick<PDFDocumentProxy, 'getDestination' | 'getPageIndex'>, page: Pick<PDFPageProxy, 'getViewport' | 'getAnnotations'>): Promise<Link[]> {
  const view = page.getViewport({ scale: 1 });
  const out: Link[] = [];
  for (const one of (await page.getAnnotations()) as { subtype?: string; url?: string; dest?: unknown; rect: [number, number, number, number] }[]) {
    if (one.subtype !== 'Link') continue;
    let to: Link['to'] | undefined;
    if (one.url && /^(https?|mailto):/i.test(one.url)) to = one.url;
    else if (one.dest) {
      const way = typeof one.dest === 'string' ? await file.getDestination(one.dest) : one.dest;
      const first: unknown = Array.isArray(way) ? way[0] : null;
      const index = typeof first === 'number' ? first : first ? await file.getPageIndex(first as never).catch(() => -1) : -1;
      if (index >= 0) to = { page: index + 1 };
    }
    if (!to) continue;
    const [left, low, right, high] = one.rect;
    const [ax = 0, ay = 0] = view.convertToViewportPoint(left, low) as number[];
    const [bx = 0, by = 0] = view.convertToViewportPoint(right, high) as number[];
    out.push({ left: Math.min(ax, bx), top: Math.min(ay, by), width: Math.abs(ax - bx), height: Math.abs(ay - by), to });
  }
  return out;
}
