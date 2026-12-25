// The app on a made-up organization in memory: for trying it, for its checks
// and for pictures. The address can ask for an awkward case: ?me=dana,
// ?plug=off, ?slow, ?out, ?tasks for lists that mail can add to, ?big for an
// inbox with that many conversations, ?notes for that many more notes, ?large
// for a channel with 100,000 messages and 300 more channels, and ?rows for a
// table with that many rows. ?events for that many in a year, or ?events=none
// for nobody with a calendar. ?invited brings an invitation and an answer to
// one. ?beside puts a calendar and a file next to the channels of the crew.
// ?only=chat is the app that is only that one, and ?app what every app for a
// phone has. ?told brings a notice for each of several apps, and ?beside-us=chat+main
// says which others are on the phone.
// Never part of what a server sends.

import { type Auth, backStill, go, isBehind, madeUpDevice, Start } from '@node-black/app';
import { withChannels } from '@node-black/chat-web/stand-in';
import { type Asking, memoryKeep, nodeOf, Problem, refOf, type SignedIn, type Ways, type Wire } from '@node-black/client';
import { standIn, THEN, tidewater, type World } from '@node-black/client/stand-in';
import { withCalendars } from '@node-black/calendar-web/stand-in';
import { withDomains } from '@node-black/domain-web/stand-in';
import { withForms } from '@node-black/form-web/stand-in';
import { withMail } from '@node-black/mail-web/stand-in';
import { withNotes } from '@node-black/notes-web/stand-in';
import { withRepositories } from '@node-black/repository-web/stand-in';
import { withTables } from '@node-black/table-web/stand-in';
import { say, type Sync } from '@node-black/ui';
import { DRIVERS } from './drivers.ts';

const asked = new URLSearchParams(location.search);
/** What drivers bring to the made-up organization. */
const filled = (world: World): World => {
  const events = asked.get('events');
  const noted = withNotes(withRepositories(THEN)(world), { now: THEN, many: Number(asked.get('notes') ?? 0) });
  const tables = withTables(withForms(noted, { now: THEN }), { now: THEN, rows: Number(asked.get('rows') ?? 0) });
  const others = withChannels(THEN, { large: asked.has('large'), beside: asked.has('beside') })(withMail(tables, { now: THEN, big: Number(asked.get('big') ?? 0), tasks: asked.has('tasks') }));
  const all = withCalendars(withDomains(THEN)(others), { now: THEN, many: Number(events) || 0, invited: asked.has('invited') });
  const told: World['notices'] = [
    { to: 'sam', what: 'driver', id: 'mentioned', on: 'harbor', about: '#message/m5', who: 'lee', at: THEN - 60_000, said: 'mentioned you: "He still talks about it."' },
    { to: 'sam', what: 'commented', on: 'launch', about: '#event/call', who: 'dana', at: THEN - 90_000, said: 'commented on Launch call' },
  ];
  if (asked.has('told')) return { ...all, notices: [...told, ...(all.notices ?? [])] };
  return events === 'none' ? { ...all, nodes: all.nodes.filter((one) => one.kind !== 'calendar') } : all;
};
const played = standIn({ me: asked.get('me') ?? 'sam', wait: asked.has('slow') ? 60_000 : 0, world: filled });
let isOut = asked.has('out') || location.pathname.startsWith('/invite/');
const signedOut = () => new Problem({ error: 'signed_out' });
const wire: Wire = Object.assign(Object.create(played) as Wire, { run: ((op, input, options) => (isOut ? Promise.reject(signedOut()) : played.run(op, input, options))) as Wire['run'] });

const ASKING: Readonly<Record<string, Asking>> = {
  claude: { kind: 'ai', app: 'Claude', avatar: null, goes_to: 'ai.example' },
  'claude-here': { kind: 'ai', app: 'Claude Code', avatar: null, goes_to: null },
  'as-claude': { kind: 'ai', app: 'Claude', avatar: 'claude', goes_to: 'ai.example' },
  phone: { kind: 'device', app: 'Phone of Sam', avatar: null, goes_to: null },
};
const tooOld = (): never => { throw new Problem({ error: 'refused', why: 'this request is too old. Start again in the program that wants to connect' }); };
/** Where the program would wait. Here it is only a picture, so nothing leaves. */
const back = (said: Record<string, string>) => ({ go: new URL(`/icon.svg?${new URLSearchParams(said)}`, location.href).href });

/** Any name and `harbor` as the password. The code `welcome` is for Lee. */
function auth(): Auth {
  let ways: Ways = { password: true, passkeys: [{ id: 'k1', name: 'MacBook', made: THEN - 400 * 86_400_000 }, { id: 'k2', name: 'Phone', made: THEN - 35 * 86_400_000 }] };
  let proven = false;
  const enter = async (id: string): Promise<SignedIn> => {
    played.as(id);
    isOut = false;
    return { user: (await played.run('me', {})).user, connection: { id: 'here', name: 'This browser', kind: 'browser', user: { id, name: id, avatar: false }, made: THEN, made_by: { id, name: id, avatar: false }, used: THEN, until: null, on: true, limits: { level: 'admin', only: null } } };
  };
  const sure = () => { if (!proven) throw new Problem({ error: 'refused', why: 'show that it is you first' }, undefined, true); };
  const isHarbor = (password: string) => { if (password !== 'harbor') throw new Problem({ error: 'refused', why: 'the name or the password is wrong' }); };
  return {
    password: async (user, password) => { isHarbor(password); return enter(user); },
    passkey: () => enter('sam'),
    passkeysWork: () => true,
    invitation: async (code) => {
      if (code !== 'welcome') throw new Problem({ error: 'not_found', what: 'this invitation' });
      return { user: { id: 'lee', handle: 'lee', name: 'Lee', avatar: false, state: 'new', picture: null, status: null, quiet: false, connects: [], made: THEN } };
    },
    accept: async (_, password) => { if (password.length < 10) throw new Problem({ error: 'bad_input', field: 'password', why: 'needs at least 10 letters' }); return enter('lee'); },
    acceptWithPasskey: () => enter('lee'),
    ways: async () => ways,
    prove: async (password) => { isHarbor(password); proven = true; },
    proveWithPasskey: async () => { proven = true; },
    setPassword: async () => { sure(); ways = { ...ways, password: true }; },
    addPasskey: async (name) => { sure(); const id = `k${ways.passkeys.length + 1}`; ways = { ...ways, passkeys: [...ways.passkeys, { id, name: name || 'This browser', made: THEN }] }; return { id }; },
    removePasskey: async (id) => { sure(); ways = { ...ways, passkeys: ways.passkeys.filter((one) => one.id !== id) }; },
    // `?request=claude` is an AI, `claude-here` one on this device, `as-claude` one
    // that wants to be the avatar, and `phone` an app of ours.
    asking: async (id) => ASKING[id] ?? tooOld(),
    letIn: async (id, limits = {}) => {
      sure();
      const { kind, app, avatar } = ASKING[id] ?? tooOld();
      const { name = app, level = 'read', only = null } = limits;
      if (kind === 'ai') await played.run('connect', { user: avatar, name, kind, level, only: only && [...only] });
      return back({ code: 'made-up', name, ...(kind === 'ai' && { level, only: only?.join(' ') ?? 'everything' }) });
    },
    turnAway: async () => back({ error: 'access_denied' }),
    signOut: async () => { isOut = true; },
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
export default () => <Start {...inApp} {...(asked.get('only') && { only: asked.get('only') ?? '' })} wire={wire} auth={signIn} drivers={DRIVERS} device={device} keep={keep} now={() => THEN} timeZone="UTC" hour12={false} />;
