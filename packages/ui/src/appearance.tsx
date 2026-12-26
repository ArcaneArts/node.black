// How one thing looks to everybody: its color, and an emoji or a picture. Takes
// effect at once, and shows the thing itself above, in the light and in the dark.

import { ImagePlus } from 'lucide-react';
import { type CSSProperties, type KeyboardEvent, useEffect, useRef, useState } from 'react';
import './appearance.css';
import { Act, ActRow } from './acts.tsx';
import { OneOf } from './choose.tsx';
import { PickColor } from './color.tsx';
import { PRESETS, sameShade, type Shade, TODAY } from './colors.ts';
import { DropArea } from './drop.tsx';
import { type Lead, LeadMark, shadeStyle } from './marks.tsx';
import { Signs } from './sign.tsx';

type Mark = 'none' | 'emoji' | 'picture';
const markOf = (sign: Lead['sign']): Mark => (!sign ? 'none' : 'emoji' in sign ? 'emoji' : 'picture');

/** The colors in a row, with the one that is on. `custom` is any other. */
function Shades({ value, custom, onPick, onCustom }: { value: Shade | null | undefined; custom: boolean; onPick: (shade: Shade | null) => void; onCustom: () => void }) {
  const on = custom ? 'custom' : value === null ? 'none' : value && PRESETS.find((one) => sameShade(one.shade, value))?.id;
  const all = [
    { id: 'none', name: 'No color', does: () => onPick(null) },
    ...PRESETS.map(({ id, name, shade }) => ({ id: id as string, name, shade, does: () => onPick(shade) })),
    { id: 'custom', name: 'Custom', does: onCustom },
  ];
  const first = on ?? 'none';
  const step = (e: KeyboardEvent<HTMLDivElement>) => {
    const by = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 }[e.key];
    if (!by) return;
    e.preventDefault();
    const dots = [...e.currentTarget.querySelectorAll<HTMLElement>('button')];
    dots[(dots.indexOf(document.activeElement as HTMLElement) + by + dots.length) % dots.length]?.focus();
  };
  return (
    <div className="nb-shades" role="radiogroup" aria-label="Color" onKeyDown={step}>
      {all.map((one) => (
        <button key={one.id} type="button" role="radio" aria-checked={on === one.id} aria-label={one.name} title={one.name} tabIndex={one.id === first ? 0 : -1} data-dot={'shade' in one ? '' : one.id} data-shade={'shade' in one ? '' : undefined} style={'shade' in one ? shadeStyle(one.shade) : undefined} onClick={one.does}><i aria-hidden /></button>
      ))}
    </div>
  );
}

/** One of the two brightnesses, in the colors that the page has on. What a style sheet
 * says is worked out for the page as a whole, so it has to be said again here. */
const inside = (which: 'light' | 'dark'): CSSProperties => {
  const worn = document.documentElement.style;
  const both = (name: 'ground' | 'text' | 'muted') => worn.getPropertyValue(`--${name}`) || `light-dark(${TODAY.light[name]}, ${TODAY.dark[name]})`;
  return { colorScheme: which, '--ground': both('ground'), '--text': both('text'), '--muted': both('muted') } as CSSProperties;
};

/** What somebody customizes. Draw it in a `Dialog`. */
export function Appearance({ name, lead, onShade, onEmoji, onPicture, problem }: {
  /** What it is called, or `3 things`. */
  name: string;
  /** How it looks now, with `shade` and `sign`. */
  lead: Lead;
  /** Null for no color. */
  onShade: (shade: Shade | null) => void;
  /** Null takes away whatever it has, also a picture. */
  onEmoji: (emoji: string | null) => void;
  onPicture: (file: File) => void;
  /** Why the last picture could not be used. */
  problem?: string | undefined;
}) {
  const shade = lead.shade ?? null;
  const [tried, setTried] = useState<Shade | null>(null);
  const [custom, setCustom] = useState(() => shade !== null && !PRESETS.some((one) => sameShade(one.shade, shade)));
  const [mark, setMark] = useState<Mark>(() => markOf(lead.sign));
  // A picture can also come in while something else is chosen.
  const has = markOf(lead.sign);
  useEffect(() => { if (has !== 'none') setMark(has); }, [has]);
  const input = useRef<HTMLInputElement>(null);
  const take = (files: Iterable<File>) => {
    const file = [...files].find((one) => one.type.startsWith('image/'));
    if (file) onPicture(file);
    return file !== undefined;
  };
  const pastes = useRef(take);
  pastes.current = take;
  useEffect(() => {
    const paste = (e: ClipboardEvent) => { if (pastes.current(e.clipboardData?.files ?? [])) e.preventDefault(); };
    addEventListener('paste', paste);
    return () => removeEventListener('paste', paste);
  }, []);
  const shown: Lead = { ...lead, shade: (tried ?? shade) || undefined };
  return (
    <DropArea onFiles={(files) => take(files)} says={() => 'Drop to use this picture'}>
      <div className="nb-appearance">
        <div className="nb-appearance-shown" aria-hidden>
          {(['light', 'dark'] as const).map((which) => (
            <div key={which} style={inside(which)}>
              <LeadMark lead={shown} size={64} />
              <span><LeadMark lead={shown} /><b>{name}</b></span>
            </div>
          ))}
        </div>
        <h3>Color</h3>
        <Shades value={shade} custom={custom} onCustom={() => setCustom(true)} onPick={(to) => { setCustom(false); onShade(to); }} />
        {custom && <PickColor name="Custom" note="How light it is depends on what is behind it" value={shade} clears="No color" onTry={setTried} onPick={(to) => { if (!to) setCustom(false); onShade(to && to.saturation > 0 ? { hue: Math.round(to.hue) % 360, saturation: Math.round(to.saturation) } : null); }} />}
        <h3>Emoji or picture</h3>
        <OneOf label="Emoji or picture" value={mark} options={[{ id: 'none', name: 'None' }, { id: 'emoji', name: 'Emoji' }, { id: 'picture', name: 'Picture' }]} onPick={(to) => { setMark(to); if (to === 'none' && has !== 'none') onEmoji(null); }} />
        {mark === 'emoji' && <Signs onPick={onEmoji} />}
        {mark === 'picture' && (
          <div className="nb-appearance-picture">
            <ActRow><Act do={{ label: has === 'picture' ? 'Another picture' : 'Choose a picture', icon: ImagePlus, does: () => input.current?.click() }} /></ActRow>
            <p data-problem={problem ? '' : undefined} role={problem ? 'alert' : undefined}>{problem ?? 'Or drop or paste one here. Its middle is used, as a square.'}</p>
            <input ref={input} type="file" accept="image/*" hidden onChange={(e) => { take(e.target.files ?? []); e.target.value = ''; }} />
          </div>
        )}
      </div>
    </DropArea>
  );
}
