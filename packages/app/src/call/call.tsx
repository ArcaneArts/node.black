// Calls on the screen: the button in the title of a conversation, the line that
// says who is talking, the bar that stays, the page with everybody, and ringing.

import { type CallNow, type Client, type Entry, nodeOf, refOf, useAsk, useClient, useGoing, useList, useNode } from '@node-black/client';
import { Act, type Acts, acts, CallBar, CallControls, type Caller, CallStage, Dialog, type Live, Nothing, type Pickable, PickOne, Ringing, say, Screen, Section, show, Strip, Switch, Text, useClock } from '@node-black/ui';
import { Headphones, LogIn, Mic, MicOff, MonitorUp, MonitorX, PhoneOff, Settings2, Video, VideoOff, Volume2 } from 'lucide-react';
import { useCallback, useEffect, useMemo, useState, useSyncExternalStore } from 'react';
import { useOfflineStrip } from '../node-screen.tsx';
import { go, replace, toPath, toRef, useRoute } from '../route.ts';
import { useAddress, useKinds } from '../setup.tsx';
import { type Calling, callingOf, type Going, type State } from './calling.ts';
import { canShare, cannotCall, chosen, type Device, devices, type Known, stayAwake } from './media.ts';
import { mayRing, readyToRing, ringing } from './ring.ts';

/** Where everybody in the call is. */
export const CALL = '/call';

function useCalling(): [Calling, State] {
  const calling = callingOf(useClient());
  return [calling, useSyncExternalStore(calling.subscribe, calling.get)];
}

/** What people are called, by ID. */
function useNames(): (id: string) => string {
  const { items } = useList('avatars', {});
  return useMemo(() => {
    const names = new Map(items.map((one) => [one.id, one.name]));
    return (id) => names.get(id) ?? 'Somebody';
  }, [items]);
}

/** The call that goes on at a node, if there is one. */
export function useCallAt(node: string): CallNow | undefined {
  const { data } = useAsk('calls', {});
  const ref = refOf(nodeOf(node));
  return data?.find((one) => one.ref === ref);
}

/** Everybody who is in a call right now, by node. For a list of conversations. */
export function useCalls(): ReadonlyMap<string, readonly string[]> {
  const { data } = useAsk('calls', {});
  return useMemo(() => new Map((data ?? []).map((one) => [one.ref, one.who.map((each) => each.user.id)])), [data]);
}

/** Joins, or says why nobody can call from here. A page that came over plain
 * HTTP gets no microphone, and that is something people can do something about. */
function join(client: Client, ref: string): void {
  const not = cannotCall();
  if (not) return void show((close) => <Dialog title={not.title} onClose={close}><Text>{not.why}</Text></Dialog>);
  const calling = callingOf(client);
  const state = calling.get();
  if (state.is !== 'none' && state.ref !== refOf(nodeOf(ref))) say('You left the other call');
  void calling.join(ref);
}

const mayStart = (node: Entry): boolean => node.level === 'write' || node.level === 'admin';

/** For the `tools` of a conversation: starts a call, joins the one that goes on,
 * or leaves it. */
export function CallButton({ node }: { node: Entry }) {
  const client = useClient();
  const { kind } = useKinds();
  const { online } = useGoing();
  const [calling, state] = useCalling();
  const call = useCallAt(node.ref);
  if (!kind(node.kind)?.calls || node.level === null) return null;
  const mine = state.is !== 'none' && state.ref === refOf(nodeOf(node.ref));
  if (mine) return <Act quiet busy={state.is === 'joining'} do={{ label: 'Leave the call', icon: PhoneOff, does: () => calling.leave() }} />;
  return (
    <Act quiet do={{
      label: call ? 'Join the call' : 'Start a call', icon: Headphones, does: () => join(client, node.ref),
      not: () => (!online ? 'Calls need a connection' : call || mayStart(node) ? undefined : 'Starting a call needs Write'),
    }} />
  );
}

/** For a conversation: who is talking there, and one press to join them. Nothing
 * without a call, or once somebody is in it. */
export function CallStrip({ node }: { node: Entry }) {
  const client = useClient();
  const nameOf = useNames();
  const [, state] = useCalling();
  const call = useCallAt(node.ref);
  if (!call || call.who.length === 0 || (state.is !== 'none' && state.ref === call.ref)) return null;
  const who = [...new Set(call.who.map((one) => one.user.id))];
  const names = who.map((id) => nameOf(id));
  const said = names.length > 2 ? `${names.slice(0, 2).join(', ')} and ${names.length - 2} more are` : `${names.join(' and ')} ${names.length > 1 ? 'are' : 'is'}`;
  return <Strip who={who} act={{ label: 'Join', icon: LogIn, does: () => join(client, node.ref) }}>{said} in a call here</Strip>;
}

/** What somebody does in a call. The microphone first, because a phone has room
 * for one. */
function useCallActs(calling: Calling, now: Going | undefined): Acts {
  const { sound = false, camera = false, sharing = false } = now ?? {};
  return useMemo((): Acts => {
    const of = acts()('call', {
      sound: { label: sound ? 'Turn off the microphone' : 'Turn on the microphone', icon: sound ? Mic : MicOff, keys: 'Mod+Shift+M', does: () => void calling.sound(!sound) },
      camera: { label: camera ? 'Turn off the camera' : 'Turn on the camera', icon: camera ? Video : VideoOff, does: () => void calling.camera(!camera) },
      share: { label: sharing ? 'Stop showing your screen' : 'Show your screen', icon: sharing ? MonitorX : MonitorUp, fits: canShare, does: () => void calling.share(!sharing) },
    });
    return [of.sound, of.camera, of.share];
  }, [calling, sound, camera, sharing]);
}

/** What is not as it should be with somebody, in two words. */
const wrongWith = (link: Going['guests'][number]['link']): Live | undefined =>
  (link === 'there' ? undefined : link === 'weak' ? { tone: 'attention', text: 'Bad connection' } : link === 'coming' ? { tone: 'moving', text: 'Connecting' } : { tone: 'trouble', text: 'No connection' });

function useCallers(now: Going | undefined): readonly Caller[] {
  return useMemo(() => (now?.guests ?? []).map((one): Caller => ({
    id: one.id, who: one.user, you: one.you, speaking: one.speaking, silent: !one.sound, camera: one.camera, screen: one.screen, live: wrongWith(one.link),
  })), [now?.guests]);
}

const ALONE = { ringing: { tone: 'moving', text: 'Ringing' }, declined: { tone: 'quiet', text: 'Not now, they said' }, unanswered: { tone: 'quiet', text: 'No answer' } } as const satisfies Record<string, Live>;

/** What matters most right now, for the line in the bar. */
function useNews(now: Going | undefined): Live | undefined {
  const nameOf = useNames();
  const { online } = useGoing();
  if (!now) return undefined;
  if (now.mute) return { tone: 'attention', text: 'Press to hear the others' };
  const lost = now.guests.find((one) => one.link === 'lost');
  if (lost) return { tone: 'trouble', text: `No connection to ${nameOf(lost.user)}` };
  if (!online) return { tone: 'attention', text: 'No server. The call goes on.' };
  if (now.guests.some((one) => one.link === 'coming')) return { tone: 'moving', text: 'Connecting' };
  if (now.trouble) return { tone: 'attention', text: 'Nobody hears you' };
  if (now.alone) return ALONE[now.alone];
  const weak = now.guests.find((one) => one.link === 'weak');
  if (weak) return { tone: 'attention', text: `Bad connection to ${nameOf(weak.user)}` };
  const shows = now.guests.find((one) => one.screen && !one.you);
  return shows && { tone: 'someone', text: `${nameOf(shows.user)} shows a screen` };
}

/** The name of where a call is. A conversation is called after the others. */
const useNameAt = (ref: string | null): string => useNode(ref).data?.name ?? 'Call';

/** What goes on while somebody looks at other pages. In the `during` of the
 * `Shell`, once. */
export function DuringCall() {
  const [calling, state] = useCalling();
  const now = state.is === 'in' ? state : undefined;
  const name = useNameAt(state.is === 'none' ? null : state.ref);
  const all = useCallActs(calling, now);
  const callers = useCallers(now);
  const live = useNews(now);
  const leave = { label: 'Leave the call', does: () => calling.leave() };
  const { now: clock } = useClock();
  const route = useRoute();
  // Whoever signs out is out of the call as well.
  useEffect(() => () => calling.leave(), [calling]);
  // Its page has the same buttons, large.
  if (state.is === 'none' || (now && route.is === 'page' && `/${route.page}` === CALL)) return null;
  if (!now) return <CallBar name={name} to={toRef(state.ref)} started={clock()} callers={[]} live={{ tone: 'moving', text: 'Waiting for the microphone' }} acts={[]} leave={leave} />;
  return <CallBar name={name} to={CALL} started={now.started} callers={callers} live={live} acts={all} leave={leave} />;
}

/** The page with everybody in the call. */
export function CallPage() {
  const [calling, state] = useCalling();
  const now = state.is === 'in' ? state : undefined;
  const { data: node } = useNode(now?.ref ?? null);
  const address = useAddress();
  const { leadOf } = useKinds();
  const all = useCallActs(calling, now);
  const callers = useCallers(now);
  const offline = useOfflineStrip();
  const [home, setHome] = useState<string>();
  const to = node && address(node);
  if (to && to !== home) setHome(to);
  // Pressing the bar is a press, which is all that the browser wanted.
  useEffect(() => { if (now?.mute) calling.hearThem(); }, [calling, now?.mute]);
  // Somebody looks at it, and presses nothing.
  const going = now !== undefined;
  useEffect(() => (going ? stayAwake() : undefined), [going]);
  // It is over, so there is nothing to see here any more.
  useEffect(() => { if (home && !now) replace(home); }, [home, now]);
  if (!now) return <Screen title="Call"><Nothing title="You are in no call" icon={Headphones}>Open a channel or a conversation, and press the button with the headphones.</Nothing></Screen>;
  const lost = now.guests.filter((one) => one.link === 'lost');
  return (
    <Screen
      title={node?.name ?? 'Call'} {...(node && { lead: leadOf(node) })} back={{ to: home ?? toPath('/'), name: node?.name ?? 'the conversation' }} room="full" acts={all} on={undefined}
      tools={<Act quiet do={{ label: 'Microphone, camera and speaker', icon: Settings2, does: () => { show((close) => <Devices onClose={close} />); } }} />}
      strip={offline ?? (now.trouble ? <Strip act={{ label: 'Try again', does: () => void calling.sound(true) }}>{now.trouble}</Strip>
        : lost.length > 0 ? <Strip tone="trouble">{lost.length === 1 ? 'One connection' : `${lost.length} connections`} could not be made. {now.relayed ? 'It keeps trying, also through the server.' : 'If you are in different networks, the server has to pass the call on, and whoever runs it can turn that on. It keeps trying.'}</Strip> : undefined)}
      foot={<CallControls acts={all} leave={{ label: 'Leave the call', does: () => calling.leave() }} />}
    >
      <CallStage callers={callers} />
    </Screen>
  );
}

const ABOUT = { microphone: ['Microphone', Mic], camera: ['Camera', Video], speaker: ['Speaker', Volume2] } as const;

/** Which microphone, camera and speaker. It counts from now on, on this
 * device. */
function Devices({ onClose }: { onClose: () => void }) {
  const [calling, state] = useCalling();
  const [found, setFound] = useState<Readonly<Record<Device, readonly Known[]>>>();
  const [now, setNow] = useState(chosen);
  const look = useCallback(() => void devices().then(setFound, () => {}), []);
  useEffect(() => {
    look();
    navigator.mediaDevices.addEventListener('devicechange', look);
    return () => navigator.mediaDevices.removeEventListener('devicechange', look);
  }, [look]);
  const kinds = (Object.keys(ABOUT) as Device[]).filter((kind) => (found?.[kind].length ?? 0) > 0);
  return (
    <Dialog title="Microphone, camera and speaker" onClose={onClose}>
      {kinds.map((kind) => {
        const [name, icon] = ABOUT[kind];
        const options = (found?.[kind] ?? []).map((one): Pickable => ({ ...one, icon }));
        const value = options.find((one) => one.id === now[kind])?.id ?? options[0]?.id ?? null;
        return (
          <Section key={kind} title={name} quiet>
            <PickOne label={name} options={options} value={value} onPick={(id) => { if (id) { setNow({ ...now, [kind]: id }); void calling.pick(kind, id); } }} />
          </Section>
        );
      })}
      {state.is === 'in' && state.relayed && (
        <Switch
          name="Hide my address" on={now.hidden ?? false} onSwitch={(hidden) => { setNow({ ...now, hidden }); calling.hide(hidden); }}
          note={now.hidden ? 'Everything goes through the server' : 'Whoever is in the call can find out your IP address'}
        />
      )}
      {found && kinds.length === 0 && <Text>The browser names them once one of them is in use.</Text>}
      {found && !kinds.includes('speaker') && kinds.length > 0 && <Text>The sound comes out where this device plays everything else.</Text>}
    </Dialog>
  );
}

/** Says that somebody calls, on every page. Only for conversations that ring. */
export function RingingCalls() {
  const client = useClient();
  const { data } = useAsk('calls', {});
  const [, state] = useCalling();
  const { now } = useClock();
  const [, later] = useState(0);
  const all = (data ?? []).filter((one) => one.rings !== null && one.rings > now() && !one.away.includes(client.me) && !one.who.some((each) => each.user.id === client.me));
  const next = all[0];
  const { data: node } = useNode(next?.ref ?? null);
  const { data: settings } = useAsk('get_notice_settings', next ? {} : null);
  const other = useNameAt(state.is === 'none' ? null : state.ref);
  useEffect(readyToRing, []);
  // The one who hears it last might be offline by then.
  useEffect(() => {
    if (!next?.rings) return;
    const timer = setTimeout(() => later((n) => n + 1), Math.max(0, next.rings - now()) + 50);
    return () => clearTimeout(timer);
  }, [next?.id, next?.rings, now]);
  const on = next && [next.ref, ...(node?.above.map((one) => one.ref) ?? [])];
  const aloud = on !== undefined && settings !== undefined && state.is === 'none' && mayRing(settings, on, now());
  useEffect(() => (aloud ? ringing() : undefined), [aloud, next?.id]);
  if (!next) return null;
  const decline = () => void client.wire.run('leave_call', { ref: next.ref, screen: null }).catch(() => {});
  // Between two people the name of the other says it all.
  const several = node !== undefined && node.name.includes(',');
  return (
    <Ringing
      who={next.by} name={several ? node.name : undefined} note={state.is === 'none' ? undefined : `Answering leaves the call in ${other}`} onDecline={decline}
      onAnswer={() => { join(client, next.ref); go(toRef(next.ref)); }}
    />
  );
}
