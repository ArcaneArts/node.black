// Colors by how they look and not by how a screen mixes them. In OKLCH, turning
// the hue leaves the lightness about where it was, which RGB and HSL do not.

/** Red, green and blue, each from 0 to 1, as they are written down. */
export type Rgb = readonly [number, number, number];

const curve = (v: number) => (v <= 0.0031308 ? 12.92 * v : 1.055 * v ** (1 / 2.4) - 0.055);
const straight = (v: number) => (v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4);

/** Lightness from 0 to 1, how strong a color is, and its hue in degrees, as
 * light. A part below 0 or above 1 is a color that no screen shows. */
function mixed(l: number, c: number, h: number): Rgb {
  const [a, b] = [c * Math.cos((h * Math.PI) / 180), c * Math.sin((h * Math.PI) / 180)];
  const x = (l + 0.3963377774 * a + 0.2158037573 * b) ** 3;
  const y = (l - 0.1055613458 * a - 0.0638541728 * b) ** 3;
  const z = (l - 0.0894841775 * a - 1.291485548 * b) ** 3;
  return [4.0767416621 * x - 3.3077115913 * y + 0.2309699292 * z, -1.2684380046 * x + 2.6097574011 * y - 0.3413193965 * z, -0.0041960863 * x - 0.7034186147 * y + 1.707614701 * z];
}
const shows = (all: Rgb) => all.every((one) => one >= -0.0001 && one <= 1.0001);

/** The strongest that a hue can be at a lightness. */
export function strongest(l: number, h: number): number {
  let [low, high] = [0, 0.4];
  for (let i = 0; i < 20; i += 1) {
    const middle = (low + high) / 2;
    if (shows(mixed(l, middle, h))) low = middle;
    else high = middle;
  }
  return low;
}

/** A color for the screen. One that is too strong for it gets weaker, and keeps
 * its hue and its lightness. */
export function onScreen(l: number, c: number, h: number): Rgb {
  const all = mixed(l, Math.min(c, strongest(l, h)), h);
  // As it is written down, so that whoever measures it measures what is shown.
  return all.map((one) => Math.round(curve(Math.min(1, Math.max(0, one))) * 255) / 255) as unknown as Rgb;
}

export const hex = (color: Rgb): string => `#${color.map((one) => Math.round(one * 255).toString(16).padStart(2, '0')).join('')}`;
export const fromHex = (text: string): Rgb => [1, 3, 5].map((at) => Number.parseInt(text.slice(at, at + 2), 16) / 255) as unknown as Rgb;

/** Black or white of some strength on top of a color, as the fills of `base.css` are. */
export const over = (below: Rgb, above: Rgb, strength: number): Rgb => below.map((one, i) => one + ((above[i] ?? 0) - one) * strength) as unknown as Rgb;

const light = (color: Rgb) => { const [r, g, b] = color.map(straight) as [number, number, number]; return 0.2126 * r + 0.7152 * g + 0.0722 * b; };
/** How well two colors can be told apart, from 1 to 21. Text needs 4.5, and
 * something large or a control 3. These are the numbers of WCAG. */
export function contrast(one: Rgb, other: Rgb): number {
  const [a, b] = [light(one), light(other)];
  return (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05);
}
