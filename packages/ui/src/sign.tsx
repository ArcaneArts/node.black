// Picking an emoji. A few hundred that people use, found by what they are
// called, and any other by typing or pasting it.

import { Search } from 'lucide-react';
import { Popover } from 'radix-ui';
import { useMemo, useState } from 'react';
import './sign.css';
import { Dialog } from './dialog.tsx';
import { held } from './store.ts';
import type { At } from './types.ts';
import { PHONE, useMedia } from './width.ts';

const SIGNS: readonly [group: string, all: string][] = [
  ['Used most', '👍 yes good thumbs up|👎 no bad thumbs down|❤️ love heart|😂 laugh tears funny|🎉 party celebrate hooray|🙏 thanks please|👀 looking eyes seen|✅ done check yes|🔥 fire hot|💯 hundred exactly|🙌 praise hands|👏 clap applause|🤔 think hmm|😢 sad cry|😮 wow surprised|🚀 ship launch rocket'],
  ['Faces', '😀 happy grin|😄 smile happy|😅 sweat relief|😉 wink|😊 blush smile|😍 love eyes|😎 cool sunglasses|🙂 slight smile|🙃 upside down silly|😐 neutral|😑 expressionless|😬 awkward grimace|🙄 eye roll|😴 sleep tired|🥱 yawn bored|😷 sick mask|🤒 ill fever|🤯 mind blown|🥳 party face|😇 innocent angel|🤓 nerd|🧐 inspect monocle|😕 confused|🙁 frown|😞 disappointed|😭 sob cry|😤 huff proud|😠 angry|😱 scream shock|🤗 hug|🤫 quiet shh|🤐 zip secret|🫠 melt|🫡 salute|🤷 shrug dunno|🤦 facepalm'],
  ['Hands and people', '👋 wave hello bye|🤝 handshake deal|✌️ peace two|🤞 fingers crossed luck|👌 ok perfect|🤏 small little|💪 strong muscle|👉 point right|👈 point left|👆 point up above|👇 point down below|✋ stop hand|🖐️ five hand|✍️ write|🧠 brain smart|🫶 heart hands|🧑‍💻 coding work computer|🕵️ detective search|🤖 robot ai'],
  ['Work', '📌 pin|📎 clip attach|📅 calendar date|⏰ alarm time|⏳ wait hourglass|📈 up growth chart|📉 down chart|📊 bars chart|📝 note write|📖 read book|📦 package box|📁 folder|🔒 locked private|🔓 open unlocked|🔑 key|🔧 fix wrench tool|🛠️ tools build|🐛 bug|🧪 test experiment|💡 idea light|💻 laptop|📱 phone|🖨️ printer|✉️ mail letter|📣 announce|🔔 bell notice|🔕 mute quiet|🧹 clean broom|♻️ recycle refactor|💰 money'],
  ['Signs', '❌ no wrong cross|⚠️ warning careful|❗ important|❓ question|➕ plus add|➖ minus|🔴 red|🟠 orange|🟡 yellow|🟢 green go|🔵 blue|⚪ white|⚫ black|⭐ star favorite|✨ sparkles new|💥 boom crash|⬆️ up|⬇️ down|➡️ right next|⬅️ left back|🔁 repeat again|🆕 new|🆗 ok|🚫 forbidden no|⛔ stop|🏁 finish done|🚧 in progress construction'],
  ['Everything else', '☕ coffee|🍵 tea|🍺 beer|🍕 pizza|🍰 cake birthday|🍪 cookie|🎂 birthday|🎁 gift present|🏆 trophy win|🥇 first gold|⚽ ball sport|🎵 music|🎬 film|📷 camera photo|✈️ plane travel|🚗 car|🚲 bike|🏠 home house|🏖️ beach holiday|⛵ boat sail|⚓ anchor harbor|🌧️ rain|☀️ sun|❄️ snow cold|🌈 rainbow|🌊 wave sea|🌱 grow plant|🌲 tree|🐶 dog|🐱 cat|🦆 duck|🐟 fish|🐙 octopus|🦄 unicorn'],
];
const ALL = SIGNS.map(([group, all]) => ({ group, signs: all.split('|').map((one) => ({ sign: one.slice(0, one.indexOf(' ')), words: one.slice(one.indexOf(' ') + 1) })) }));
/** One emoji, with whatever it is put together from. */
const ONE = /^(?:\p{RI}\p{RI}|\p{Emoji}(?:\p{EMod}|️⃣?)?(?:‍\p{Emoji}(?:\p{EMod}|️)?)*)$/u;
export const isSign = (text: string): boolean => ONE.test(text) && !/^[\d#*]$/.test(text);

const picking = held<{ at: At; onPick: (sign: string) => void } | null>(null);
/** Opens the choice of emoji at a place on the screen. */
export function pickSign(at: At, onPick: (sign: string) => void): void {
  picking.set(() => ({ at, onPick }));
}

/** Draws the choice. `Ui` has it already. */
export function SignHost() {
  const now = picking.use();
  const phone = useMedia(PHONE);
  if (!now) return null;
  const close = () => picking.set(() => null);
  const panel = <Signs onPick={(sign) => { close(); now.onPick(sign); }} />;
  if (phone) return <Dialog title="React" onClose={close}>{panel}</Dialog>;
  return (
    <Popover.Root open onOpenChange={(to) => !to && close()}>
      <Popover.Anchor asChild><span className="nb-menu-at" style={{ left: now.at.x, top: now.at.y }} aria-hidden /></Popover.Anchor>
      <Popover.Portal><Popover.Content className="nb-pick-panel nb-glass" data-wide align="start" sideOffset={4} collisionPadding={12} aria-label="React">{panel}</Popover.Content></Popover.Portal>
    </Popover.Root>
  );
}

export function Signs({ onPick }: { onPick: (sign: string) => void }) {
  const [text, setText] = useState('');
  const like = text.trim().toLowerCase();
  const found = useMemo(() => {
    if (like === '') return ALL;
    if (isSign(text.trim())) return [{ group: 'This one', signs: [{ sign: text.trim(), words: 'this one' }] }];
    return ALL.map(({ group, signs }) => ({ group, signs: signs.filter((one) => one.words.split(' ').some((word) => word.startsWith(like))) })).filter((one) => one.signs.length > 0);
  }, [text, like]);
  const [first] = found.flatMap((one) => one.signs);
  return (
    <div className="nb-signs">
      <label className="nb-find" data-first>
        <Search size={16} aria-hidden />
        <input value={text} placeholder="Find one, or type any emoji" aria-label="Find an emoji" autoComplete="off" spellCheck={false} onChange={(e) => setText(e.target.value)} onKeyDown={(e) => { if (e.key === 'Enter' && first) { e.preventDefault(); onPick(first.sign); } }} />
      </label>
      <div data-scroll>
        {found.map(({ group, signs }) => (
          <section key={group} aria-label={group}>
            <h3>{group}</h3>
            <div>{signs.map((one) => <button key={one.sign} type="button" aria-label={one.words} title={one.words.split(' ')[0]} onClick={() => onPick(one.sign)}>{one.sign}</button>)}</div>
          </section>
        ))}
        {found.length === 0 && <p>Nothing is called "{text}". Your keyboard may have it.</p>}
      </div>
    </div>
  );
}
