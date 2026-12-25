import { Clock, Crosshair, Mic, MicOff, MonitorUp, Reply, Trash2, Video, VideoOff } from 'lucide-react';
import { useState } from 'react';
import { Act, type Acts, CallBar, CallControls, type Caller, CallStage, Comments, Compose, Letter, type LetterFile, type LetterSize, type LetterText, Poll, Ringing, say, Shots, Thread } from '../../src/index.ts';
import type { Specimen } from '../bench.ts';
import { ago, EVERYONE, HOURS, host } from '../sample.tsx';
import { reach } from './ask.tsx';

const TALKS = [
  { id: 'boats', remarks: [{ id: 'r1', who: 'lee', at: ago(4, HOURS), text: 'Can we lose these two? They are not our boats.' }, { id: 'r2', who: 'dana', at: ago(3, HOURS), text: 'They were there. I would leave them.' }, { id: 'r5', who: 'sam', through: 'Claude on my laptop', at: ago(2, HOURS), text: 'The harbor office says they leave in March.' }] as const },
  { id: 'count', quote: 'about 140 of them', remarks: [{ id: 'r3', who: 'sam', at: ago(48), text: 'Is that people or boats? I count 128 people.', waiting: true }] as const },
  { id: 'mast', note: 'On the version from 12 Dec', remarks: [{ id: 'r4', who: 'claude', at: ago(260, HOURS), text: 'On a phone the headline runs into this mast.' }] as const },
];

const evening = (color: string) => `data:image/svg+xml,${encodeURIComponent(`<svg xmlns="http://www.w3.org/2000/svg" width="400" height="300"><rect width="400" height="300" fill="${color}"/><circle cx="260" cy="110" r="34" fill="#fdf3d8"/></svg>`)}`;
const HALF: LetterText = {
  to: [{ name: 'Noor Aziz', address: 'noor@example.org' }], cc: [], bcc: [], subject: 'Re: Is the harbor closed on Friday?',
  text: 'Hello Noor,\n\nonly from noon. The crane is working then, and nobody should be on the jetty.\n\nLee',
};
/** Keeps what is written, as an app would. */
export function Writing({ start = HALF, as: first, files: had = [], open = true }: { start?: LetterText; as: LetterSize; files?: readonly LetterFile[]; open?: boolean }) {
  const [value, setValue] = useState(start);
  const [as, setAs] = useState(first);
  const [files, setFiles] = useState(had);
  const [on, setOn] = useState(open);
  if (!on) return <Act do={{ label: 'Write', does: () => setOn(true) }} />;
  return (
    <Letter
      value={value} onChange={setValue} as={as} onSize={setAs} suggest={reach} files={files}
      senders={[{ id: 'support', name: 'Tidewater <support@tidewater.example>' }, { id: 'lee', name: 'Lee <lee@tidewater.example>' }]}
      onFiles={(all) => setFiles([...files, ...all.map((one) => ({ id: one.name, name: one.name, bytes: one.size }))])} onNoFile={(id) => setFiles(files.filter((one) => one.id !== id))}
      onSend={() => { say(`Goes to ${value.to.length + value.cc.length + value.bcc.length}`, () => {}); }} onClose={() => setOn(false)}
      quoted="Hello, we wanted to come by on Friday, but somebody told us that the harbor is closed. Is that true?"
      more={[{ id: 'letter.later', label: 'Send later', icon: Clock, does: () => {} }, '-', { id: 'letter.drop', label: 'Throw away', icon: Trash2, does: () => setOn(false) }]}
      state={{ tone: 'quiet', text: 'Saved' }}
    />
  );
}

const IN_CALL: Acts = [
  { id: 'call.sound', label: 'Turn off the microphone', icon: Mic, does: () => {} },
  { id: 'call.camera', label: 'Turn on the camera', icon: VideoOff, does: () => {} },
  { id: 'call.share', label: 'Show your screen', icon: MonitorUp, does: () => {} },
];
const LEAVE = { label: 'Leave the call', does: () => {} };
const CALLERS: Caller[] = [
  { id: '1', who: 'sam', you: true, silent: true },
  { id: '2', who: 'dana', speaking: true },
  { id: '3', who: 'lee', live: { tone: 'moving', text: 'Connecting' } },
  { id: '4', who: 'mika', live: { tone: 'trouble', text: 'No connection' } },
];
let painted: MediaStream | undefined;
/** Something that moves like a screen would, without anybody's screen. */
function picture(): MediaStream {
  if (painted) return painted;
  const paper = document.createElement('canvas');
  [paper.width, paper.height] = [960, 600];
  const pen = paper.getContext('2d');
  const paint = () => {
    if (!pen) return;
    pen.fillStyle = '#e9e7e0';
    pen.fillRect(0, 0, 960, 600);
    pen.fillStyle = '#55524a';
    for (let i = 0; i < 12; i++) pen.fillRect(70, 70 + i * 40, 300 + ((i * 211) % 480), 14);
  };
  paint();
  setInterval(paint, 500);
  painted = paper.captureStream(2);
  return painted;
}

export const TALK: Specimen[] = [
  { of: 'CallBar', state: 'three talk', draw: () => <CallBar name="harbor" to="/call" started={ago(12)} callers={CALLERS.slice(0, 3)} acts={IN_CALL} leave={LEAVE} /> },
  { of: 'CallBar', state: 'somebody cannot be reached', draw: () => <CallBar name="Minutes of the spring meeting" to="/call" started={ago(95)} callers={[...CALLERS, { id: '5', who: 'noor' }]} live={{ tone: 'trouble', text: 'No connection to Mika Holm' }} acts={[{ id: 'call.sound', label: 'Turn on the microphone', icon: MicOff, does: () => {} }, { id: 'call.camera', label: 'Turn off the camera', icon: Video, does: () => {} }]} leave={LEAVE} /> },
  { of: 'CallStage', state: 'only faces', wide: true, draw: () => <div style={{ display: 'flex', height: 380 }}><CallStage callers={CALLERS} /></div> },
  { of: 'CallStage', state: 'somebody shows a screen', wide: true, draw: () => <div style={{ display: 'flex', height: 380 }}><CallStage callers={CALLERS.map((one) => (one.who === 'dana' ? { ...one, screen: picture(), camera: picture() } : one))} /></div> },
  { of: 'CallControls', state: 'in a call', draw: () => <CallControls acts={IN_CALL} leave={LEAVE} /> },
  { of: 'Ringing', state: 'somebody calls', draw: () => <div style={{ translate: '0', height: 90 }}><Ringing who="dana" onAnswer={() => say('Answered')} onDecline={() => say('Declined')} /></div> },
  { of: 'Comments', state: 'one chosen', draw: () => <Comments talks={TALKS} chosen="boats" onChoose={() => {}} onWrite={() => {}} onReply={() => {}} onDone={() => {}} tools={<Act quiet do={{ label: 'Point at a spot', icon: Crosshair, does: () => {} }} />} /> },
  { of: 'Comments', state: 'none yet', draw: () => <Comments talks={[]} onWrite={() => {}} onReply={() => {}} onDone={() => {}} /> },
  { of: 'Comments', state: 'only Read', draw: () => <Comments talks={TALKS.slice(0, 1)} onWrite={() => {}} onReply={() => {}} onDone={() => {}} not={<><span>You can read this. Commenting needs Write.</span><Act plain do={{ label: 'Ask Dana', does: () => {} }} /></>} /> },
  { of: 'Compose', state: 'empty, and with files', draw: () => <div className="nb-panel-in"><Compose label="Write a comment" onSend={() => {}} /><Compose label="Message #harbor" files start="Is the crane free on Friday? @Le" onSend={() => {}} about="The lease ends in March" onNotAbout={() => {}} suggest={{ '@': (typed) => EVERYONE.map((id) => ({ id, name: host.person(id).name, face: id })).filter((one) => one.name.toLowerCase().startsWith(typed.toLowerCase())) }} /></div> },
  {
    of: 'Thread', state: 'a chat', wide: true, draw: () => (
      <Thread
        label="Messages in #harbor" newFrom="m5" typing={['dana']} onReact={() => {}}
        messages={[
          { id: 'm1', who: 'lee', at: ago(26, HOURS), body: 'The crane is booked for Friday, but only until noon.' },
          { id: 'm2', who: 'lee', at: ago(26 * 60 - 1), body: 'After that it goes to the fishing boats.' },
          { id: 'm3', who: 'dana', at: ago(80), body: 'Then we do the two heavy ones first.', reactions: [{ sign: '👍', who: ['sam', 'lee'] }, { sign: '⚓', who: ['claude'] }], replies: { count: 3, who: ['sam', 'lee'], last: ago(40) } },
          { id: 'm4', who: 'claude', at: ago(62), body: 'I moved both to 8:00 in the launch calendar and told the harbor office.', edited: true },
          { id: 'm5', who: 'dana', at: ago(12), body: '@Sam can you bring the long ropes?', loud: true },
          { id: 'm6', who: 'sam', at: ago(1), body: 'Yes. They are still in the old boathouse.', answers: { who: 'dana', text: '@Sam can you bring the long ropes?' }, state: 'failed' },
        ]}
      />
    ),
  },
  {
    of: 'Poll', state: 'one answer', draw: () => <Poll label="When do we lift the boats?" note="open until Friday, 12:00" onPick={() => {}} options={[{ id: '0', name: 'Friday morning, before the wind comes', who: ['sam', 'dana', 'claude'] }, { id: '1', name: 'Saturday', who: ['lee'] }, { id: '2', name: 'Not at all', who: [] }]} />,
  },
  {
    of: 'Poll', state: 'several answers, and it is over', draw: () => <Poll label="Who brings what?" many note="and it is over" options={[{ id: '0', name: 'Ropes', who: ['sam', 'dana'] }, { id: '1', name: 'Soup', who: ['lee', 'sam'] }, { id: '2', name: 'Good weather', who: ['dana'] }]} />,
  },
  {
    of: 'Shots', state: 'three, and one that is not there', wide: true, draw: () => (
      <Shots label="Pictures" all={[...['#26354f', '#c97b4a', '#4c7a5a'].map((color, i) => ({ id: color, name: `Evening ${i + 1}.jpg`, source: evening(color), width: i === 1 ? 3 : 4, height: i === 1 ? 4 : 3, onSave: () => say('Saved') })), { id: 'gone', name: 'boat that sank.jpg', source: 'data:image/png;base64,' }]} />
    ),
  },
  {
    of: 'Thread', state: 'letters', wide: true, draw: () => (
      <Thread
        label="Is the harbor closed on Friday?" as="letters" quick={[{ id: 'letter.reply', label: 'Reply', icon: Reply, does: () => {} }]}
        messages={[
          { id: 'l1', who: { name: 'Noor Aziz', address: 'noor@gullrock.example' }, at: ago(5, HOURS), to: 'support', start: 'Hello, we wanted to come by on Friday, but somebody told us', body: 'Hello, we wanted to come by on Friday, but somebody told us that the harbor is closed. Is that true?' },
          { id: 'l2', who: 'lee', at: ago(3, HOURS), to: 'Noor Aziz', start: 'Only from noon. The crane is working then.', body: 'Only from noon. The crane is working then, and nobody should be on the jetty. Before that you are welcome.' },
          // Calls themselves by the ID of a user, and still gets no face from it.
          { id: 'l3', who: { name: 'sam', address: 'sam@elsewhere.example' }, at: ago(1, HOURS), to: 'support', body: 'Please send the plans for the crane to this address.' },
        ]}
      />
    ),
  },
  { of: 'Letter', state: 'under what it answers, with files', wide: true, draw: () => <Writing as="under" files={[{ id: 'a', name: 'jetty.pdf', bytes: 420_000 }, { id: 'b', name: 'crane plan.png', progress: 0.4 }]} /> },
  { of: 'Letter', state: 'in a corner, and as a page: press', draw: () => <Writing as="corner" open={false} /> },
];
