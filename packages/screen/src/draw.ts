// Puts a picture together on a canvas.

import type { Picture, Ready } from './session.ts';

/** Exactly the colors that were sent. */
const EXACT = { colorSpaceConversion: 'none', premultiplyAlpha: 'none' } as const;
const mimeOf = ({ how }: Ready) => ('png' in how ? 'image/png' : 'image/jpeg');

export function drawsOn(canvas: HTMLCanvasElement): (picture: Picture) => Promise<void> {
  const ink = canvas.getContext('2d', { alpha: false, desynchronized: true });
  const before = document.createElement('canvas');
  const old = before.getContext('2d', { alpha: false });
  return async ({ width, height, parts }) => {
    if (!ink || !old) throw new Error('This browser cannot draw');
    // All of them first. A half of a picture is never shown.
    const images = await Promise.all(parts.map((part) => (part.bytes ? createImageBitmap(new Blob([part.bytes as Uint8Array<ArrayBuffer>], { type: mimeOf(part) }), EXACT) : undefined)));
    if (canvas.width !== width || canvas.height !== height) [canvas.width, canvas.height] = [width, height];
    // What moved is from the picture before, also where another part is new by now.
    if (parts.some(({ how }) => 'from' in how)) {
      if (before.width !== width || before.height !== height) [before.width, before.height] = [width, height];
      old.drawImage(canvas, 0, 0);
    }
    parts.forEach(({ x, y, w, h, how }, i) => {
      if ('from' in how) ink.drawImage(before, how.from.x, how.from.y, w, h, x, y, w, h);
      else if ('fill' in how) {
        ink.fillStyle = `#${how.fill.toString(16).padStart(6, '0')}`;
        ink.fillRect(x, y, w, h);
      } else {
        const image = images[i];
        if (image) ink.drawImage(image, x, y);
        image?.close();
      }
    });
  };
}
