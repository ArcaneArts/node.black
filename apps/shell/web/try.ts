// Tries everything the phone plugin does, on a phone or a simulator. Only in builds for ourselves:
// open nbk-main:/try. A line starts with "ok" or "WRONG", and is in the log of the phone too, after
// "try:". With nbk-main:/try?all it does everything that needs no person, and then says "done".
// `check-android.sh` and `apps.yml` read that.

import { invoke } from '@tauri-apps/api/core';
import { hand } from './hand.ts';
import { about, onArrived, phone } from './phone.ts';

const said = document.getElementById('said')!;
const acts = document.getElementById('acts')!;
function say(text: string) {
  const line = document.createElement('p');
  line.textContent = text;
  said.prepend(line);
  void invoke('said', { line: `try: ${text}` });
}
const check = (what: string, right: boolean, more: unknown = '') => say(`${right ? 'ok' : 'WRONG'} ${what} ${typeof more === 'string' ? more : JSON.stringify(more)}`);
const alone: (() => Promise<unknown>)[] = [];
/** `by: 'itself'` needs nobody to press or answer anything. */
function act(name: string, run: () => Promise<unknown>, by?: 'itself') {
  const button = document.createElement('button');
  button.textContent = name;
  const once = () => run().catch((e: unknown) => check(name, false, JSON.stringify(e) ?? String(e)));
  button.onclick = () => void once();
  acts.append(button);
  if (by) alone.push(once);
}

const wait = (ms: number) => new Promise((done) => setTimeout(done, ms));

const here = await about();
say(`${here.name} on ${here.system}, web view ${(/Chrome\/([\d.]+)/.exec(navigator.userAgent) ?? /Version\/([\d.]+)/.exec(navigator.userAgent))?.[1] ?? '?'}`);

/** What the page thinks it has to stay away from. */
function edges() {
  const probe = document.createElement('div');
  probe.style.cssText = 'position:fixed;padding:env(safe-area-inset-top) env(safe-area-inset-right) env(safe-area-inset-bottom) env(safe-area-inset-left)';
  document.body.append(probe);
  const { paddingTop, paddingBottom } = getComputedStyle(probe);
  probe.remove();
  return `${innerWidth}x${innerHeight}, body ${document.body.clientHeight}, top ${paddingTop}, bottom ${paddingBottom}, ${matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light'}`;
}

act('Edges', async () => say(edges()), 'itself');
act('Background', async () => say(`worked in the background ${JSON.stringify((await about()).looked.slice(-4).map((one) => ({ ...one, at: new Date(one.at).toTimeString().slice(0, 8) })))}`), 'itself');
act('Secret', async () => check('a secret comes back, and goes', await invoke<boolean>('try_secret')), 'itself');
act('Calls', async () => {
  // Without opening a microphone. Whether people hear each other takes two people.
  const has = { secure: isSecureContext, devices: typeof navigator.mediaDevices?.getUserMedia === 'function', connections: typeof RTCPeerConnection === 'function' };
  check('a page can ask for a microphone', has.secure && has.devices, has);
  if (!has.connections) return check('two connections find each other', false, has);
  const [one, two] = [new RTCPeerConnection(), new RTCPeerConnection()];
  one.onicecandidate = ({ candidate }) => { if (candidate) void two.addIceCandidate(candidate); };
  two.onicecandidate = ({ candidate }) => { if (candidate) void one.addIceCandidate(candidate); };
  for (const kind of ['audio', 'video'] as const) one.addTransceiver(kind);
  await one.setLocalDescription(await one.createOffer());
  await two.setRemoteDescription(one.localDescription!);
  await two.setLocalDescription(await two.createAnswer());
  await one.setRemoteDescription(two.localDescription!);
  for (let i = 0; i < 100 && one.connectionState !== 'connected'; i++) await wait(100);
  check('two connections find each other', one.connectionState === 'connected', one.connectionState);
  one.close();
  two.close();
}, 'itself');
act('Nobody there', async () => {
  const said = await invoke('find_server', { text: 'http://127.0.0.1:9' }).then(() => 'found one', (e: { unreachable?: string }) => e.unreachable);
  check('a server that is not there', typeof said === 'string' && said !== 'found one', said);
}, 'itself');
act('Somebody there', async () => {
  // `check-android.sh` answers there. From an emulator that address is the computer it runs on.
  const found = await invoke<{ name: string | null }>('find_server', { text: new URLSearchParams(location.search).get('server') ?? 'localhost:4790' });
  check('a server that is there', true, found);
}, new URLSearchParams(location.search).has('server') ? 'itself' : undefined);
document.getElementById('field')!.addEventListener('focus', () => void (async () => {
  const seen = () => visualViewport?.height ?? innerHeight;
  const before = seen();
  // Right after a phone has started, its keyboard takes a while.
  for (let i = 0; i < 60 && seen() > before - 100; i++) await wait(250);
  if (seen() > before - 100) return say('no keyboard came');
  await wait(600);
  const { bottom } = document.getElementById('field')!.getBoundingClientRect();
  check('the field is above the keyboard', bottom <= seen() + 1 && bottom > seen() - 60, `${Math.round(bottom)} of ${Math.round(seen())}. ${edges()}`);
})());

act('May we tell', async () => say(await phone.askToTell()));
act('Tell now', () => phone.tell({ id: 'now', title: 'Standup', body: 'In 10 minutes', link: '/try.html?from=notice' }));
act('Forget reminders', async () => {
  await phone.remind([]);
  check('nothing waits', (await phone.reminders()).waiting.length === 0);
}, 'itself');
act('Many reminders', async () => {
  const from = Date.now() + 86_400_000;
  await phone.remind(Array.from({ length: 200 }, (_, i) => ({ id: `r${i}`, at: from + i * 60_000, title: `Number ${i}` })));
  const { waiting, all } = await phone.reminders();
  // An iPhone takes none before somebody has allowed notices. They wait with us until then.
  const may = (await phone.mayTell()) === 'yes';
  check('all 200 are kept, the soonest first', all === 200 && (!may || waiting.some((one) => one.id === 'r0')), `${waiting.length} in the phone${may ? '' : ', nobody has allowed notices'}`);
  await phone.remind([]);
}, 'itself');
act('Hand over', async () => {
  for (const size of [0, 5, (1 << 20) + 7, 12 << 20]) {
    const bytes = new Uint8Array(size).map((_, i) => (i * 31 + (i >> 12)) & 255);
    const begun = performance.now();
    const name = await hand(new Blob([bytes]));
    const took = Math.round(performance.now() - begun);
    const hash = [...new Uint8Array(await crypto.subtle.digest('SHA-256', bytes))].map((b) => b.toString(16).padStart(2, '0')).join('');
    const got = await invoke<{ size: number; sha256: string }>('handed_is', { name });
    check(`${size} bytes arrive as they were`, got.size === size && got.sha256 === hash, `${took} ms`);
  }
}, 'itself');
act('Share a file', async () => {
  const handed = await hand(new Blob(['# From the app\n\nIt went out as a file.\n']));
  say(`shared: ${await phone.share({ files: [{ handed, name: 'From the app.md' }] })}`);
});
act('Share', async () => say(`shared: ${await phone.share({ text: 'A note', url: 'https://example.org/node/k29x' })}`));
act('Something hidden', async () => {
  await phone.cover(true);
  await phone.cover(false);
  await phone.copySecret('gone in a second', 1);
  check('the phone can cover the app, and copies what it forgets', true);
}, 'itself');
// Then look at the list of open apps, and paste somewhere else before and after.
act('Cover', () => phone.cover(true));
act('Uncover', () => phone.cover(false));
act('Copy for 20 seconds', async () => {
  await phone.copySecret('plover-egg-basket', 20);
  say(`copied at ${new Date().toTimeString().slice(0, 8)}`);
});
const LOOK = { edge: { light: '#eaf4ff', dark: '#03172c' }, sheet: { light: '#f8fcff', dark: '#0f2438' } };
act('Look dark', () => phone.look({ brightness: 'dark', ...LOOK }));
act('Look like the system', () => phone.look({ brightness: null, edge: { light: '#fbfbfa', dark: '#0e0e0f' }, sheet: { light: '#ffffff', dark: '#1a1a1c' } }));
act('Remind', async () => {
  const at = Date.now() + 20_000;
  await phone.remind([{ id: 'soon', at, title: 'Lunch with Dana', body: 'Harbor cafe', link: '/try.html?from=reminder' }, { id: 'later', at: at + 3_600_000, title: 'Later' }]);
  const { waiting, all } = await phone.reminders();
  if ((await phone.mayTell()) !== 'yes') return check('both wait until somebody allows notices', all === 2, all);
  const soon = waiting.find((one) => one.id === 'soon');
  check('the reminder waits for the right moment', soon !== undefined && Math.abs(soon.at - at) < 2000, soon ? `${soon.at - at} ms off` : 'it is not there');
  check('both wait', waiting.length === 2, waiting.length);
}, 'itself');

if (location.search) say(`came with ${location.search}`);
await onArrived(here, (what) => {
  say(`arrived ${JSON.stringify(what)}`);
  if (what.link?.startsWith('/lists')) location.href = '/lists.html';
});
if (new URLSearchParams(location.search).has('all')) {
  for (const one of alone) await one();
  say('done');
}
