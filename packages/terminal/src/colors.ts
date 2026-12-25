// The colors of a terminal, from those of the app.

import type { ITheme } from '@xterm/xterm';

/** Those that programs name, as they are readable on a light and on a dark ground.
 * In the order that programs number them. */
const LIGHT = ['#24242a', '#c4302b', '#1a7f37', '#8a6100', '#1f6feb', '#8250df', '#0b7a75', '#6e6e76', '#55555c', '#d9423c', '#2da44e', '#a87900', '#3b82f6', '#9a6bea', '#12908a', '#3a3a40'];
const DARK = ['#3a3a40', '#ff6b66', '#4ac26b', '#e3b341', '#6cb0ff', '#b99aff', '#4fd1c5', '#c8c8ce', '#77777f', '#ff8e8a', '#6fdd8b', '#f2cc60', '#93c5ff', '#d2bcff', '#7ee6dc', '#f4f4f6'];
const NAMES = ['black', 'red', 'green', 'yellow', 'blue', 'magenta', 'cyan', 'white', 'brightBlack', 'brightRed', 'brightGreen', 'brightYellow', 'brightBlue', 'brightMagenta', 'brightCyan', 'brightWhite'] as const;

/** A color as a browser writes it, whatever it was written as: what draws the
 * terminal knows neither variables nor mixed colors. */
function plain(color: string, box: HTMLElement): string {
  const probe = document.createElement('i');
  probe.style.cssText = `position:absolute;visibility:hidden;color:${color}`;
  box.append(probe);
  const { color: now } = getComputedStyle(probe);
  probe.remove();
  const dot = document.createElement('canvas').getContext('2d', { willReadFrequently: true });
  if (!dot) return now;
  dot.canvas.width = dot.canvas.height = 1;
  dot.fillStyle = now;
  dot.fillRect(0, 0, 1, 1);
  const [red = 0, green = 0, blue = 0] = dot.getImageData(0, 0, 1, 1).data;
  return `#${[red, green, blue].map((part) => part.toString(16).padStart(2, '0')).join('')}`;
}

const bright = (hex: string): number => [1, 3, 5].reduce((all, at) => all + Number.parseInt(hex.slice(at, at + 2), 16), 0) / 765;

/** The colors for whatever theme is on where it stands. */
export function themeOf(box: HTMLElement): ITheme {
  const [ground, text] = [plain('var(--ground)', box), plain('var(--text)', box)];
  const set = bright(ground) > 0.5 ? LIGHT : DARK;
  return {
    background: ground, foreground: text, cursor: text, cursorAccent: ground,
    selectionBackground: plain('color-mix(in srgb, var(--tint-blue) 34%, var(--ground))', box),
    selectionInactiveBackground: plain('color-mix(in srgb, var(--text) 16%, var(--ground))', box),
    ...Object.fromEntries(NAMES.map((name, i) => [name, set[i]])),
  };
}
