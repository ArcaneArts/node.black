// What somebody can choose about colors, and every color that follows from it.
// Where a color is read or pressed, it is worked out from how well it can be told
// apart from what is behind it. So it stays readable at every hue, and nobody has
// to look at all of them.

import { contrast, fromHex, hex, over, onScreen, type Rgb, strongest } from './oklch.ts';
import type { Tint } from './types.ts';

/** A hue in degrees, and how much of it, from 0 to 100. */
export interface Shade {
  hue: number;
  saturation: number;
}

export interface Colors {
  /** Null follows the device. */
  brightness: 'light' | 'dark' | null;
  /** Pure black or pure white behind everything. */
  contrast: boolean;
  /** What a screen is for, and what is chosen. Null is black or white. */
  accent: Shade | null;
  /** What everything stands on. Null has no color. */
  surface: Shade | null;
}
/** Nothing was chosen. */
export const PLAIN: Colors = { brightness: null, contrast: false, accent: null, surface: null };

/** The colors as a page wears them. */
export interface Worn {
  brightness: 'light' | 'dark' | null;
  contrast: boolean;
  /** Only what differs from `base.css`, by the name of the variable. */
  all: Readonly<Record<string, string>>;
  /** What is behind the page, for the bars of a browser or a phone. */
  edge: { light: string; dark: string };
  /** What is behind something that came up from below. A phone shows it in the
   * corners of its keyboard. */
  sheet: { light: string; dark: string };
}

/** Makes sense of what is kept, whoever wrote it. */
export function shadeOf(value: unknown): Shade | null {
  if (typeof value !== 'object' || value === null || !('hue' in value) || !('saturation' in value)) return null;
  const { hue, saturation } = value;
  if (typeof hue !== 'number' || typeof saturation !== 'number' || !Number.isFinite(hue) || !Number.isFinite(saturation)) return null;
  return { hue: ((hue % 360) + 360) % 360, saturation: Math.min(100, Math.max(0, saturation)) };
}

const [BLACK, WHITE]: [Rgb, Rgb] = [[0, 0, 0], [1, 1, 1]];

/** `base.css` has the same. A test compares them. */
export const TODAY = {
  light: { ground: '#fbfbfa', panel: '#ffffff', glass: '#ffffff', text: '#19191a', muted: '#66666a', faint: '#a3a3a8', strong: '#19191a', on: '#ffffff', fills: [3.5, 6.5, 11], glassy: 78 },
  dark: { ground: '#0e0e0f', panel: '#1a1a1c', glass: '#262629', text: '#ededee', muted: '#9b9ba1', faint: '#5c5c62', strong: '#f2f2f3', on: '#101011', fills: [5, 9, 15], glassy: 74 },
} as const;

/** How light each surface is without a color and with all of it, and how strong
 * that color is. Much more, and what means trouble could not be read on it. */
const SURFACES = {
  light: { ground: [0.988, 0.962, 0.028], panel: [1, 0.988, 0.012], glass: [1, 0.988, 0.012] },
  dark: { ground: [0.164, 0.2, 0.042], panel: [0.218, 0.256, 0.048], glass: [0.27, 0.308, 0.05] },
} as const;

/** One of the two brightnesses, with every color in it. */
export interface Side {
  ground: Rgb;
  panel: Rgb;
  glass: Rgb;
  text: Rgb;
  muted: Rgb;
  faint: Rgb;
  strong: Rgb;
  on: Rgb;
  /** Black or white on top of a surface, in percent. */
  fills: readonly [number, number, number];
  /** How much of the page is covered by something that floats, in percent. */
  glassy: number;
}

/** The lightness closest to what is behind it that can still be told apart from
 * it this well. */
function apart(dark: boolean, behind: Rgb, wanted: number, color: (l: number) => Rgb): number {
  // In the dark a lighter color stands out more, and otherwise a darker one.
  let [no, yes] = dark ? [0, 1] : [1, 0];
  for (let i = 0; i < 18; i += 1) {
    const middle = (no + yes) / 2;
    if (contrast(color(middle), behind) >= wanted) yes = middle;
    else no = middle;
  }
  return yes;
}

export function side(which: 'light' | 'dark', { contrast: strong, accent, surface }: Colors): Side {
  const dark = which === 'dark';
  const today = TODAY[which];
  const hue = surface?.hue ?? 0;
  const much = (surface?.saturation ?? 0) / 100;
  const plain = much === 0;
  const pure = dark ? BLACK : WHITE;
  const standsOn = (name: 'ground' | 'panel' | 'glass'): Rgb => {
    if (strong) return pure;
    if (plain) return fromHex(today[name]);
    const [none, all, most] = SURFACES[which][name];
    return onScreen(none + (all - none) * much, most * much, hue);
  };
  const [ground, panel, glass] = [standsOn('ground'), standsOn('panel'), standsOn('glass')];
  // Whichever of the two is harder to read on.
  const behind = dark ? panel : ground;
  const was = fromHex(dark ? today.panel : today.ground);
  const words = (name: 'text' | 'muted' | 'faint', tinge: number, atLeast: number): Rgb => {
    if (!strong && plain) return fromHex(today[name]);
    const color = (l: number) => onScreen(l, tinge * much, hue);
    // As easy to read as without a color.
    return color(apart(dark, behind, strong ? atLeast : contrast(fromHex(today[name]), was), color));
  };
  const part = (accent?.saturation ?? 0) / 100;
  let act: Rgb = strong ? (dark ? WHITE : BLACK) : fromHex(today.strong);
  if (accent && part > 0) {
    const strength = (l: number) => onScreen(l, part * strongest(l, accent.hue), accent.hue);
    const least = apart(dark, behind, strong ? 7 : 4.6, strength);
    // Bright enough to have a color at all, which is more than it needs in the dark.
    const full = dark ? Math.max(least, 0.7) : least;
    const none = strong ? (dark ? 1 : 0) : dark ? 0.962 : 0.215;
    // A little of a color is black or white with a tinge, and not a dull gray.
    act = strength(none + (full - none) * Math.min(1, part / 0.35));
  }
  return {
    ground, panel, glass,
    text: strong ? (dark ? WHITE : BLACK) : words('text', 0.012, 0), muted: words('muted', 0.03, 9), faint: words('faint', 0.03, 4.6),
    strong: act, on: strong ? pure : fromHex(today.on),
    fills: strong ? (dark ? [12, 19, 27] : [7, 12, 20]) : today.fills, glassy: strong ? 100 : today.glassy,
  };
}

/** The colors to choose from for a thing of one's own, in the order of a rainbow. Each
 * is close to the `--tint-…` with the same name. */
export const PRESETS: readonly { id: Tint; name: string; shade: Shade }[] = [
  { id: 'red', name: 'Red', shade: { hue: 24, saturation: 82 } },
  { id: 'orange', name: 'Orange', shade: { hue: 48, saturation: 90 } },
  { id: 'yellow', name: 'Yellow', shade: { hue: 84, saturation: 100 } },
  { id: 'green', name: 'Green', shade: { hue: 145, saturation: 88 } },
  { id: 'teal', name: 'Teal', shade: { hue: 180, saturation: 100 } },
  { id: 'blue', name: 'Blue', shade: { hue: 255, saturation: 88 } },
  { id: 'purple', name: 'Purple', shade: { hue: 292, saturation: 78 } },
  { id: 'pink', name: 'Pink', shade: { hue: 356, saturation: 76 } },
];
export const sameShade = (one: Shade | null | undefined, other: Shade | null | undefined): boolean => one?.hue === other?.hue && one?.saturation === other?.saturation;

/** What is the hardest to see a color on: whatever surface somebody chose, with a row
 * on it that is chosen. Of all of them in the light that is the darkest, and in the
 * dark the lightest. The strongest fill is only there while a menu is open. */
const hardest = (() => {
  const known = new Map<string, Rgb>();
  return (which: 'light' | 'dark', strong: boolean): Rgb => {
    const key = `${which} ${strong}`;
    let worst = known.get(key);
    if (!worst) {
      const all = Array.from({ length: 37 }, (_, i) => side(which, { ...PLAIN, contrast: strong, surface: i === 36 ? null : { hue: i * 10, saturation: 100 } }));
      const pure = which === 'light' ? BLACK : WHITE;
      worst = all.flatMap((it) => [filled(which, it, 'ground', 1), filled(which, it, 'panel', 1)]).reduce((a, b) => (contrast(b, pure) < contrast(a, pure) ? b : a));
      known.set(key, worst);
    }
    return worst;
  };
})();

/** The color of a thing as it is drawn: the hue and the strength that somebody chose,
 * as light as it has to be to be seen wherever that thing may stand. So it needs to
 * know nothing about the page. */
export function drawn(which: 'light' | 'dark', { hue, saturation }: Shade, strong = false): Rgb {
  const dark = which === 'dark';
  const color = (l: number) => onScreen(l, (saturation / 100) * strongest(l, hue), hue);
  const least = apart(dark, hardest(which, strong), strong ? 4.5 : 3, color);
  // In the dark it may be lighter than it has to be, or there is little color in it.
  return color(dark ? Math.max(least, 0.72) : least);
}

const drawnBefore = new Map<string, { plain: string; strong: string }>();
/** The same for a style sheet: as usual, and in high contrast. */
export function drawnAs(shade: Shade): { plain: string; strong: string } {
  const key = `${shade.hue} ${shade.saturation}`;
  let all = drawnBefore.get(key);
  if (!all) {
    const both = (strong: boolean) => `light-dark(${hex(drawn('light', shade, strong))}, ${hex(drawn('dark', shade, strong))})`;
    all = { plain: both(false), strong: both(true) };
    // Somebody who drags a color goes through a few hundred.
    if (drawnBefore.size > 2000) drawnBefore.clear();
    drawnBefore.set(key, all);
  }
  return all;
}

/** The color of content for a style: one of the few with a name, or any that somebody
 * chose for a thing of their own, such as a calendar. */
export const tintColor = (tint: Tint | Shade): string => (typeof tint === 'string' ? `var(--tint-${tint})` : drawnAs(tint).plain);

/** What the page has to wear for these. */
export function paint(colors: Colors): Worn {
  const [light, dark] = [side('light', colors), side('dark', colors)];
  const edge = { light: hex(light.ground), dark: hex(dark.ground) };
  const sheet = { light: hex(light.panel), dark: hex(dark.panel) };
  const all: Record<string, string> = {};
  const both = (name: string, of: (it: Side) => string) => { all[name] = `light-dark(${of(light)}, ${of(dark)})`; };
  const parts = ([r, g, b]: Rgb) => [r, g, b].map((one) => Math.round(one * 255)).join(' ');
  if (colors.contrast || (colors.surface?.saturation ?? 0) > 0) {
    for (const name of ['ground', 'panel', 'text', 'muted', 'faint'] as const) both(`--${name}`, (it) => hex(it[name]));
    both('--glass', (it) => `rgb(${parts(it.glass)} / ${it.glassy}%)`);
  }
  if (colors.contrast) {
    for (const i of [0, 1, 2] as const) all[`--fill-${i + 1}`] = `light-dark(rgb(0 0 0 / ${light.fills[i]}%), rgb(255 255 255 / ${dark.fills[i]}%))`;
    // Black on black has no edge by itself.
    all['--rim'] = '0 0 0 1px light-dark(rgb(0 0 0 / 42%), rgb(255 255 255 / 46%))';
  }
  if (colors.contrast || (colors.accent?.saturation ?? 0) > 0) {
    both('--strong', (it) => hex(it.strong));
    both('--on-strong', (it) => hex(it.on));
  }
  return { brightness: colors.brightness, contrast: colors.contrast, all, edge, sheet };
}

/** A surface with one of the three fills on it. */
export const filled = (which: 'light' | 'dark', it: Side, on: 'ground' | 'panel', fill: 0 | 1 | 2): Rgb => over(it[on], which === 'dark' ? WHITE : BLACK, it.fills[fill] / 100);
