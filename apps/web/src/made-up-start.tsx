// The app on a made-up organization in memory: for trying it, for its checks
// and for pictures. The address can ask for an awkward case: ?me=dana,
// ?plug=off, ?slow, ?wait for so many ms before each answer,
// ?cold where no page comes before somebody opens it, ?out, ?tasks for lists that mail can add to, ?big for an
// inbox with that many conversations, ?notes for that many more notes, ?large
// for a channel with 100,000 messages and 300 more channels, and ?rows for a
// table with that many rows. ?events for that many in a year, or ?events=none
// for nobody with a calendar. ?out is nobody signed in, ?first a server that
// nobody has been to, ?number an address that passkeys do not work at, and
// ?made-up a demo. ?invited brings an invitation and an answer to
// one. ?beside puts a calendar and a file next to the channels of the crew.
// ?mac leaves room for the buttons of a window.
// ?only=chat is the app that is only that one, and ?app what every app for a
// phone has. ?gone is a server that nobody reaches for the first two seconds. ?proven is somebody who just showed who they are, for a vault. ?told brings a notice for each of several apps, and ?beside-us=chat+main
// says which others are on the phone.
// Never part of what a server sends.

import { type Auth, backStill, bringAhead, go, isBehind, madeUpDevice, Start } from '@node-black/app';
import { withAutomations } from '@node-black/automation-web/stand-in';
import { withChannels } from '@node-black/chat-web/stand-in';
import { type AboutServer, type Asking, type Beside, memoryKeep, nodeOf, Problem, refOf, type SignedIn, type Ways, type Wire } from '@node-black/client';
import { standIn, THEN, tidewater, type World } from '@node-black/client/stand-in';
import { withCalendars } from '@node-black/calendar-web/stand-in';
import { withDomains } from '@node-black/domain-web/stand-in';
import { withForms } from '@node-black/form-web/stand-in';
import { withMail } from '@node-black/mail-web/stand-in';
import { withNotes } from '@node-black/notes-web/stand-in';
import { withRepositories } from '@node-black/repository-web/stand-in';
import { withTables } from '@node-black/table-web/stand-in';
import { withVaults } from '@node-black/vault-web/stand-in';
import { say, type Sync } from '@node-black/ui';
import { DRIVERS } from './drivers.ts';

const asked = new URLSearchParams(location.search);
/** When somebody last showed who they are, for what asks again after a while. */
let provenAt: number | undefined = asked.has('proven') ? Date.now() : undefined;
/** What drivers bring to the made-up organization. */
const filled = (world: World): World => {
  const events = asked.get('events');
  const noted = withNotes(withRepositories(THEN)(world), { now: THEN, many: Number(asked.get('notes') ?? 0) });
  const tables = withTables(withForms(noted, { now: THEN }), { now: THEN, rows: Number(asked.get('rows') ?? 0) });
  const others = withChannels(THEN, { large: asked.has('large'), beside: asked.has('beside') })(withMail(tables, { now: THEN, big: Number(asked.get('big') ?? 0), tasks: asked.has('tasks'), own: asked.has('own'), old: asked.has('old') }));
  const all = withCalendars(withAutomations(withVaults(THEN, () => provenAt)(withDomains(THEN)(others)), { now: THEN }), { now: THEN, many: Number(events) || 0, invited: asked.has('invited') });
  const told: World['notices'] = [
    { to: 'sam', what: 'driver', id: 'mentioned', on: 'harbor', about: '#message/m5', who: 'lee', at: THEN - 60_000, said: 'mentioned you: "He still talks about it."' },
    { to: 'sam', what: 'commented', on: 'launch', about: '#event/call', who: 'dana', at: THEN - 90_000, said: 'commented on Launch call' },
  ];
  if (asked.has('told')) return { ...all, notices: [...told, ...(all.notices ?? [])] };
  return events === 'none' ? { ...all, nodes: all.nodes.filter((one) => one.kind !== 'calendar') } : all;
};
const played = standIn({ me: asked.get('me') ?? 'sam', wait: asked.has('slow') ? 60_000 : Number(asked.get('wait') ?? 0), world: filled });
if (asked.has('gone')) { played.plug(false); setTimeout(() => played.plug(true), 2_000); }
let isOut = asked.has('out') || asked.has('first') || location.pathname.startsWith('/invite/');
const signedOut = () => new Problem({ error: 'signed_out' });
const wire: Wire = Object.assign(Object.create(played) as Wire, { run: ((op, input, options) => (isOut ? Promise.reject(signedOut()) : played.run(op, input, options))) as Wire['run'] });

const ASKING: Readonly<Record<string, Asking>> = {
  claude: { kind: 'mcp', app: 'Claude', goes_to: 'ai.example' },
  'claude-here': { kind: 'mcp', app: 'Claude Code', goes_to: null },
  phone: { kind: 'device', app: 'Phone of Sam', goes_to: null },
};
const tooOld = (): never => { throw new Problem({ error: 'refused', why: 'this request is too old. Start again in the program that wants to connect' }); };
/** Where the program would wait. Here it is only a picture, so nothing leaves. */
const back = (said: Record<string, string>) => ({ go: new URL(`/icon.svg?${new URLSearchParams(said)}`, location.href).href });

/** Only looks like a picture for a camera. */
const PICTURE = Array.from({ length: 29 }, (_, y) => Array.from({ length: 29 }, (_, x) => {
  const corner = (ox: number, oy: number) => {
    const far = Math.max(Math.abs(x - ox), Math.abs(y - oy));
    return far > 4 ? undefined : far === 4 || far === 2 ? '0' : '1';
  };
  return corner(3, 3) ?? corner(25, 3) ?? corner(3, 25) ?? ((x * 7 + y * 13 + x * y) % 5 < 2 ? '1' : '0');
}).join(''));
const CODES = ['K7QF-93MD-XWPT-2HVA', '8RTC-0N5E-JQ4B-YS6G', 'M3ZD-V1KA-7T9P-E0WH', '5CXR-GQ82-NB6J-F4TY', 'W9HS-3E7D-KM1V-A8QZ', 'P2BN-6YJ0-TR5C-XG4F', 'D8VK-Q1WM-93HE-7SZA', 'J4GT-ZC6P-0FNB-R2XY', '7AEH-5KSD-8WQV-M1T3', 'C0YR-B9JX-4PGN-6EDK'];

/** Any name and `123456` as the code of an app, or `harbor` as one that somebody
 * kept. The invitation `welcome` is for Lee, and is the code from the terminal. */
function auth(): Auth {
  let ways: Ways = { passkeys: [{ id: 'k1', name: 'MacBook', made: THEN - 400 * 86_400_000 }, { id: 'k2', name: 'Phone', made: THEN - 35 * 86_400_000 }], authenticator: { made: THEN - 34 * 86_400_000 }, codes: 9 };
  let proven = false;
  let fresh = asked.has('first');
  const named = !asked.has('number');
  const lee = { id: 'lee', handle: 'lee', name: 'Lee', person: false, since: null, mcp: false, state: 'new' as const, picture: null, status: null, quiet: false, connects: [], made: THEN };
  const enter = async (id: string): Promise<SignedIn> => {
    played.as(id);
    isOut = false;
    return { user: (await played.run('me', {})).user, connection: { id: 'here', name: 'This browser', kind: 'browser', user: { id, name: id }, made: THEN, made_by: { id, name: id }, used: THEN, until: null, on: true, limits: { level: 'admin', only: null } } };
  };
  const refuse = (why: string): never => { throw new Problem({ error: 'refused', why }); };
  const sure = () => { if (!proven) throw new Problem({ error: 'refused', why: 'show that it is you first' }, undefined, true); };
  const isApp = (digits: string) => { if (digits.replace(/\s/g, '') !== '123456') refuse('the name or the code is wrong'); };
  const isWelcome = (code: string) => { if (code.toLowerCase() !== 'welcome') throw new Problem({ error: 'not_found', what: 'this invitation' }); };
  return {
    about: async (): Promise<AboutServer> => ({ ways: [...(named ? ['passkey'] : []), 'authenticator', 'code', 'phone'], ...(fresh && { new: true }), ...(asked.has('made-up') && { demo: true }) }),
    authenticator: async (user, digits) => { isApp(digits); return enter(user); },
    code: async (code) => { if (code !== 'harbor' && !code.startsWith('sam')) refuse('this code is wrong, or was used already'); return enter('sam'); },
    passkey: () => enter('sam'),
    passkeysWork: () => named,
    ask: async (): Promise<Beside> => ({ code: 'K7QF-93MD', secret: 'x', link: 'https://files.example.org/let-in?code=K7QF-93MD', picture: PICTURE, lasts: 300 }),
    answer: async (_, stop) => new Promise((_done, fail) => { stop.addEventListener('abort', () => fail(new DOMException('over', 'AbortError'))); }),
    asked: async (code) => (code === 'far' ? { name: 'Firefox on Windows', proof: false, from: '203.0.113.9', near: false } : code === 'proof' ? { name: 'node.black on iPhone', proof: true, from: '192.168.1.31', near: true } : code.length > 5 ? { name: 'Safari on a Mac', proof: false, from: '192.168.1.20', near: true } : refuse('this code was used, or is too old. Get a new one')),
    say: async (_, yes) => { if (yes) sure(); },
    invitation: async (code) => { isWelcome(code); return { user: lee, first: fresh }; },
    begin: async (code, _, name) => { isWelcome(code); fresh = false; return { user: { ...lee, name } }; },
    acceptWithPasskey: async () => ({ ...(await enter('lee')), codes: CODES }),
    newAuthenticator: async (code) => { if (!code) sure(); return { id: 'a1', secret: 'JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP', link: 'otpauth://totp/x', picture: PICTURE }; },
    addAuthenticator: async (_, digits, code) => { isApp(digits); if (code) return { ...(await enter('lee')), codes: CODES }; ways = { ...ways, authenticator: { made: THEN } }; return {}; },
    ways: async () => ways,
    prove: async (proof) => { if ('digits' in proof) isApp(String(proof.digits)); proven = true; provenAt = Date.now(); },
    proveWithPasskey: async () => { proven = true; provenAt = Date.now(); return undefined; },
    forget: async () => { proven = false; provenAt = undefined; },
    addPasskey: async (name) => { sure(); const id = `k${ways.passkeys.length + 1}`; ways = { ...ways, passkeys: [...ways.passkeys, { id, name: name || 'This browser', made: THEN }] }; return { id }; },
    removePasskey: async (id) => { sure(); ways = { ...ways, passkeys: ways.passkeys.filter((one) => one.id !== id) }; },
    removeAuthenticator: async () => { sure(); ways = { ...ways, authenticator: null }; },
    newCodes: async () => { sure(); ways = { ...ways, codes: 10 }; return { codes: CODES }; },
    signOutOthers: async () => { sure(); },
    // `?request=claude` is an AI, `claude-here` one on this device, and `phone` an app
    // of ours.
    asking: async (id) => ASKING[id] ?? tooOld(),
    letIn: async (id, { avatar, name } = {}) => {
      sure();
      const { kind, app } = ASKING[id] ?? tooOld();
      if (kind === 'mcp') await played.run('connect', { user: avatar, name: name ?? app, kind });
      return back({ code: 'made-up', name: name ?? app, ...(avatar && { avatar }) });
    },
    turnAway: async () => back({ error: 'access_denied' }),
    signOut: async () => { isOut = true; },
    // Only an app can belong to another server.
    ...(asked.has('app') && { elsewhere: () => say('Where is your node.black?') }),
  };
}

const world = filled(tidewater(THEN));
const HERE: Record<string, Sync> = {};
for (const one of world.nodes) HERE[refOf(one.id)] = one.parent === null || ['users', 'projects', 'boathouse', 'budget', 'survey', 'letters', 'attic', 'photos', 'summer', 'summer-0', 'summer-1', 'summer-2', 'support', 'handbook', 'crest', 'contracts', 'lease'].includes(one.id) ? 'here' : 'online';
const device = madeUpDevice(HERE, (ref) => world.nodes.filter((one) => one.parent === nodeOf(ref)).map((one) => refOf(one.id)), innerWidth < 700 ? 'this phone' : 'this Mac');
for (const one of ['api', 'sam']) device.keep?.(refOf(one), 'always');
device.keep?.(refOf('interviews'), 'online');
device.keep?.(refOf('contracts'), 'here');
device.keep?.(refOf('insurance'), 'online');
// A computer also has folders. The system would ask which one.
if (innerWidth >= 700) {
  device.bring = (into) => void wire.run('create', { in: into, name: 'tide pictures', kind: 'folder', rename: true }).then(() => say('tide pictures is syncing'));
  device.files = { has: (ref) => ref === refOf('api'), show: () => say('Finder opens with it') };
}

if (asked.get('plug') === 'off') setTimeout(() => played.plug(false), 400);
Object.assign(window, { share: (id: string, it: { text: string; files: readonly File[] }) => DRIVERS.flatMap((one) => one.apps ?? []).find((one) => one.id === id)?.takes?.(it), wire: played, backStill, go, isBehind });

const keep = memoryKeep();
const signIn = auth();
// With ?app it is inside an app for a phone, where the page has another address
// than the server, and there is a sheet for sending things.
const others = asked.get('beside-us')?.split(' ');
const inApp = asked.has('app') ? {
  origin: 'https://files.example.org', share: (what: object) => { Object.assign(window, { sent: what }); },
  ...(others && { leads: async (app: string | undefined, address: string) => {
    const to = [app ?? 'main', 'main'].find((one) => others.includes(one));
    if (to) Object.assign(window, { left: `${to} ${address}` });
    return to !== undefined;
  } }),
  onWaiting: (count: number) => { Object.assign(window, { badge: count }); },
} : { share: null };
if (!asked.has('cold')) void bringAhead(DRIVERS);
export default () => <Start {...inApp} {...(asked.get('only') && { only: asked.get('only') ?? '' })} {...(asked.has('mac') && { titlebar: 'mac' as const })} wire={wire} auth={signIn} drivers={DRIVERS} device={device} keep={keep} now={() => THEN} timeZone="UTC" hour12={false} />;
