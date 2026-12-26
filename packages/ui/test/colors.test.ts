// Whether everything can be read, by the numbers and at every hue.

import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { test } from 'node:test';
import { type Colors, drawn, drawnAs, filled, paint, PLAIN, PRESETS, sameShade, type Shade, shadeOf, side, TODAY } from '../src/colors.ts';
import { contrast, fromHex, hex, type Rgb } from '../src/oklch.ts';
import { TINTS } from '../src/types.ts';

const css = (path: string) => readFile(new URL(path, import.meta.url), 'utf8');
/** The two values of a variable, as a style sheet says them. */
const both = (text: string, name: string) => new RegExp(`${name}: light-dark\\((#\\w+), (#\\w+)\\)`).exec(text)?.slice(1) ?? assert.fail(`${name} is not in there`);

const SIDES = ['light', 'dark'] as const;
/** Every hue, a little and all of it, for one of the two or for both. */
const SHADES: (Shade | null)[] = [null, ...Array.from({ length: 24 }, (_, i) => i * 15).flatMap((hue) => [4, 20, 45, 100].map((saturation) => ({ hue, saturation })))];
function* everything(): Generator<Colors> {
  for (const strong of [false, true]) {
    for (const surface of SHADES) yield { ...PLAIN, contrast: strong, surface };
    // Whatever stands on whatever: each accent on surfaces of every kind.
    for (const accent of SHADES) for (const hue of [0, 60, 120, 180, 240, 300]) yield { ...PLAIN, contrast: strong, accent, surface: { hue, saturation: 100 } };
  }
}
/** Worked out once, because every test wants to see all of it. */
const ALL = [...everything()].flatMap((colors) => SIDES.map((which) => ({ colors, which, it: side(which, colors) })));
type One = (typeof ALL)[number];

/** Says which one is the worst, if one is not good enough. */
function atLeast(wanted: number, of: (one: One) => readonly [Rgb, Rgb]): void {
  let least = 99;
  let at = '';
  for (const one of ALL) {
    const [color, other] = of(one);
    const now = contrast(color, other);
    if (now < least) [least, at] = [now, `${one.which} ${hex(color)} on ${hex(other)} ${JSON.stringify(one.colors)}`];
  }
  assert.ok(least >= wanted, `${least.toFixed(2)}, and it needs ${wanted}: ${at}`);
}

test('without a choice nothing is different', async () => {
  assert.deepEqual(paint(PLAIN).all, {});
  assert.deepEqual(paint({ ...PLAIN, accent: { hue: 90, saturation: 0 }, surface: { hue: 90, saturation: 0 } }).all, {});
  const base = await css('../src/base.css');
  const names = { ground: '--ground', panel: '--panel', text: '--text', muted: '--muted', faint: '--faint', strong: '--strong', on: '--on-strong' } as const;
  for (const [name, variable] of Object.entries(names)) assert.deepEqual(both(base, variable), SIDES.map((which) => TODAY[which][name as keyof typeof names]), `${variable} in colors.ts is not the one in base.css`);
});

test('text can be read at every hue', () => {
  for (const on of ['ground', 'panel'] as const) {
    atLeast(10, ({ it }) => [it.text, it[on]]);
    atLeast(5.4, ({ it }) => [it.muted, it[on]]);
    // On a row under the mouse, and on one that is chosen.
    atLeast(4.5, ({ it, which }) => [it.muted, filled(which, it, on, 1)]);
    atLeast(9, ({ it, which }) => [it.text, filled(which, it, on, 2)]);
  }
});

test('buttons and what is chosen can be read, and seen', () => {
  atLeast(4.5, ({ it }) => [it.on, it.strong]);
  for (const on of ['ground', 'panel'] as const) atLeast(4.5, ({ it }) => [it.strong, it[on]]);
});

test('what means something keeps its color, and can be read on every surface', async () => {
  const [base, code] = [await css('../src/base.css'), await css('../../editor/src/words.css')];
  const painted = paint({ brightness: 'dark', contrast: true, accent: { hue: 20, saturation: 100 }, surface: { hue: 200, saturation: 100 } });
  for (const [text, names] of [[base, ['--moving', '--trouble', '--attention', '--someone']], [code, ['--code-key', '--code-text', '--code-value', '--code-name', '--code-type', '--code-odd']]] as const) {
    for (const name of names) {
      assert.ok(!(name in painted.all), `${name} was changed`);
      const [light, dark] = both(text, name) as [string, string];
      const means = { light: fromHex(light), dark: fromHex(dark) };
      atLeast(4.5, ({ it, which }) => [means[which], it.ground]);
    }
  }
  assert.ok(!Object.keys(painted.all).some((one) => one.startsWith('--tint')), 'the color of a calendar was changed');
});

test('high contrast is pure black and pure white, whatever was chosen', () => {
  for (const { it, which, colors } of ALL) {
    if (!colors.contrast) continue;
    const pure = which === 'light' ? '#ffffff' : '#000000';
    assert.deepEqual([hex(it.ground), hex(it.panel), hex(it.glass), it.glassy], [pure, pure, pure, 100]);
    assert.equal(contrast(it.text, it.ground), 21);
    assert.ok(contrast(it.muted, it.ground) >= 8.9 && contrast(it.faint, it.ground) >= 4.5 && contrast(it.strong, it.ground) >= 6.9);
  }
  assert.deepEqual(paint({ ...PLAIN, contrast: true, surface: { hue: 40, saturation: 100 } }).edge, { light: '#ffffff', dark: '#000000' });
});

test('a chosen hue is the hue that shows', () => {
  for (const [hue, first, last] of [[25, 0, 2], [145, 1, 0], [262, 2, 0]] as const) {
    for (const which of SIDES) {
      const { strong, ground } = side(which, { ...PLAIN, accent: { hue, saturation: 90 }, surface: { hue, saturation: 100 } });
      for (const color of [strong, ground]) assert.ok((color[first] ?? 0) > (color[last] ?? 0), `hue ${hue} in the ${which} came out as ${hex(color)}`);
    }
  }
});

test('anything may be kept, and only a color is one', () => {
  assert.deepEqual(shadeOf({ hue: 30, saturation: 50 }), { hue: 30, saturation: 50 });
  assert.deepEqual(shadeOf({ hue: -30, saturation: 500 }), { hue: 330, saturation: 100 });
  for (const wrong of [null, undefined, 'blue', 7, [], {}, { hue: 'x', saturation: 1 }, { hue: Number.NaN, saturation: 1 }]) assert.equal(shadeOf(wrong), null);
});

test('a thing of any color can be seen wherever it stands', () => {
  const shades = [...PRESETS.map((one) => one.shade), ...SHADES.filter((one) => one !== null)];
  for (const strong of [false, true]) {
    for (const which of SIDES) {
      const colors = shades.map((shade) => ({ shade, color: drawn(which, shade, strong) }));
      let [least, pressed] = [99, 99];
      let at = '';
      for (const { it } of ALL.filter((one) => one.which === which && one.colors.contrast === strong && one.colors.accent === null)) {
        // On the page and in a panel, by itself, under the mouse and chosen.
        for (const behind of (['ground', 'panel'] as const).flatMap((on) => [it[on], filled(which, it, on, 0), filled(which, it, on, 1)])) {
          for (const { shade, color } of colors) {
            const now = contrast(color, behind);
            if (now < least) [least, at] = [now, `${which} ${hex(color)} on ${hex(behind)} ${JSON.stringify(shade)}`];
          }
        }
        // For as long as its menu is open it is a little harder to see.
        for (const on of ['ground', 'panel'] as const) for (const { color } of colors) pressed = Math.min(pressed, contrast(color, filled(which, it, on, 2)));
      }
      assert.ok(pressed >= 2.5, `${which}, with a menu: ${pressed.toFixed(2)}`);
      assert.ok(least >= (strong ? 4.45 : 2.95), `${least.toFixed(2)}: ${at}`);
    }
  }
});

test('the colors to choose from can be told apart, and are the ones of labels', () => {
  assert.deepEqual(PRESETS.map((one) => one.id).toSorted(), [...TINTS].toSorted());
  for (const which of SIDES) {
    const all = PRESETS.map((one) => hex(drawn(which, one.shade)));
    assert.equal(new Set(all).size, all.length);
  }
  assert.ok(sameShade({ hue: 24, saturation: 82 }, PRESETS[0]?.shade) && !sameShade(null, PRESETS[0]?.shade) && sameShade(null, undefined));
  assert.match(drawnAs({ hue: 24, saturation: 82 }).plain, /^light-dark\(#[0-9a-f]{6}, #[0-9a-f]{6}\)$/);
});
