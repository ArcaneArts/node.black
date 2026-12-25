// The colors somebody sees: what they chose, and where they chose nothing, what an
// Admin chose for everybody. Kept with the account. This device only remembers
// them for the next start, and whose they were.

import { type Choices, type Input, useAsk, useClient, useDo, useGoing } from '@node-black/client';
import { type Colors, keepColors, keptColors, OneOf, type Once, PickColor, PLAIN, say, Section, type Shade, shadeOf, Switch, Text, tryColors, wearColors, type Worn } from '@node-black/ui';
import { Contrast } from 'lucide-react';
import { useCallback, useLayoutEffect, useState } from 'react';

const [ACCENT, SURFACE, CONTRAST, BRIGHTNESS] = ['colors/accent', 'colors/surface', 'colors/contrast', 'colors/brightness'] as const;

/** What holds for somebody, from what is kept. */
export function colorsFrom({ values, defaults }: Choices): Colors {
  const brightness = values[BRIGHTNESS];
  return {
    brightness: brightness === 'light' || brightness === 'dark' ? brightness : null,
    contrast: values[CONTRAST] === true,
    accent: shadeOf(values[ACCENT]) ?? shadeOf(defaults[ACCENT]),
    surface: shadeOf(values[SURFACE]) ?? shadeOf(defaults[SURFACE]),
  };
}

/** The colors for the whole page. `ready` is false only at the first start on a
 * device, for as long as nobody knows them: drawing the app then would show it in
 * other colors first. */
export function useOwnColors(onWear?: (worn: Worn) => void): { colors: Colors | null; ready: boolean; onWear: (worn: Worn) => void } {
  const { me } = useClient();
  const { data, loading } = useAsk('get_choices', {});
  // What the page has on since before it was drawn, if that is theirs.
  const [had] = useState(() => keptColors()?.who === me);
  const known = data !== undefined;
  // Usually it has them on already. Not if the server did not know yet who this is
  // when it handed out the page.
  useLayoutEffect(() => { const it = had && !known ? keptColors() : null; if (it) wearColors(it.worn); }, []);
  const wearing = useCallback((worn: Worn) => {
    if (known) keepColors({ who: me, worn });
    onWear?.(worn);
  }, [me, known, onWear]);
  return { colors: data ? colorsFrom(data) : had ? null : PLAIN, ready: known || had || !loading, onWear: wearing };
}

/** High contrast from anywhere, for the command bar. */
export function useContrast(): Once {
  const act = useDo();
  const { data } = useAsk('get_choices', {});
  const on = data?.values[CONTRAST] === true;
  const set = (to: boolean) => act('set_choices', { values: { [CONTRAST]: to || null } });
  return { id: 'colors.contrast', label: on ? 'Turn high contrast off' : 'High contrast', icon: Contrast, does: () => { set(!on); say(on ? 'High contrast is off' : 'High contrast is on', () => { set(on); }); } };
}

/** On the page of somebody's own account. */
export function OwnColors() {
  const act = useDo();
  const { data } = useAsk('get_choices', {});
  if (!data) return null;
  const { brightness, contrast } = colorsFrom(data);
  const choose = (values: Input<'set_choices'>['values']) => act('set_choices', { values });
  const color = (name: string, note: string, key: typeof ACCENT | typeof SURFACE, tries: (shade: Shade) => Partial<Colors>) => {
    const without = shadeOf(data.defaults[key]);
    return <PickColor name={name} note={note} value={shadeOf(data.values[key])} without={without} clears={without ? 'Back to the default' : 'No color'} onTry={(shade) => tryColors(shade ? tries(shade) : {})} onPick={(shade) => { choose({ [key]: shade }); }} />;
  };
  return (
    <Section title="Colors">
      <OneOf label="Light or dark" value={brightness ?? 'device'} onPick={(id) => { choose({ [BRIGHTNESS]: id === 'device' ? null : id }); }} options={[{ id: 'device', name: 'System' }, { id: 'light', name: 'Light' }, { id: 'dark', name: 'Dark' }]} />
      <Switch name="High contrast" note="Pure black or pure white behind everything" on={contrast} onSwitch={(on) => { choose({ [CONTRAST]: on || null }); }} />
      {color('Accent', 'Buttons, and what is chosen', ACCENT, (accent) => ({ accent }))}
      {color('Background', 'What everything stands on', SURFACE, (surface) => ({ surface }))}
    </Section>
  );
}

/** For an Admin: what everybody starts with. */
export function DefaultColors({ name }: { name: string }) {
  const act = useDo();
  const { online } = useGoing();
  const { data } = useAsk('get_choices', {});
  if (!data) return null;
  const not = online ? undefined : 'Needs a connection';
  const color = (title: string, key: typeof ACCENT | typeof SURFACE, tries: (shade: Shade) => Partial<Colors>) => (
    <PickColor
      name={title} value={shadeOf(data.defaults[key])} clears="No color" not={not} onTry={(shade) => tryColors(shade ? tries(shade) : {})}
      onPick={(shade) => {
        const it = act('set_defaults', { values: { [key]: shade } });
        it.done.then(() => say(shade ? `${name} has a new color` : 'Everybody starts without a color', it.undo), () => {});
      }}
    />
  );
  const own = shadeOf(data.values[ACCENT]) ?? shadeOf(data.values[SURFACE]);
  return (
    <Section title="Colors">
      <Text quiet>What everybody here starts with. Whoever chose a color of their own keeps it. Light, dark and high contrast are for each person alone.</Text>
      {color('Accent', ACCENT, (accent) => ({ accent }))}
      {color('Background', SURFACE, (surface) => ({ surface }))}
      {own && <Text quiet small>You chose colors of your own, so you see those once you let go. They are on your page.</Text>}
    </Section>
  );
}
