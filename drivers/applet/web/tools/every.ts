// An app that uses every component there is, with all of its props. What people
// saved has to go on working, so a line in here is never changed, only added.

export const EVERY = `export default function App() {
  const [log, setLog] = useState('');
  const [open, setOpen] = useState(false);
  const did = (what) => (...given) => setLog(what + ' ' + JSON.stringify(given));
  const acts = [{ label: 'Lift', icon: 'anchor', does: did('Lift') }, { label: 'Sink', does: did('Sink'), not: 'Not today' }];
  return (
    <>
      <Headline>Seen: <Strong>{log || 'nothing'}</Strong></Headline>
      <Text quiet small>Small words <Tag tint="blue">a tag</Tag></Text>
      <Status tone="moving">on its way</Status>
      <Strip title="Careful." tone="attention">The tide is low</Strip>
      <Section title="A section" quiet><Text>In a section</Text></Section>
      <Beside><Figure name="Boats" value="12" note="Two more" /><Trend name="Rows" points={[{ at: 0, value: 1 }, { at: 86400000, value: 3 }]} /></Beside>
      <Tabs label="Sides" tabs={[{ id: 'a', name: 'Port', count: 2 }, { id: 'b', name: 'Starboard' }]} at="a" onGo={did('Tab')} />
      <List label="Short" rows={[{ id: 'r1', name: 'Plover', note: 'Second line', end: 'At the end', icon: 'sailboat', tint: 'teal' }, { id: 'r3', name: 'Dipper', live: { tone: 'trouble', text: 'Leaking' } }, { id: 'r2', name: 'Heron', user: 'sam', gone: true }]} onOpen={did('Row')} acts={acts} />
      <List label="Wide" columns={[{ id: 'c', name: 'Column' }]} rows={[{ id: 'w1', name: 'Tern', cells: ['In a cell'], group: 'A group' }]} />
      <Board label="Lanes" lanes={[{ id: 'l1', name: 'Dry', tint: 'green', cards: [{ id: 'k1', name: 'Card one', note: 'On it', who: ['sam'], tags: [{ name: 'pine', tint: 'orange' }] }] }, { id: 'l2', name: 'Wet', cards: [] }]} onMove={did('Moved')} onOpen={did('Card')} acts={acts} />
      <Checklist label="Ticks" items={[{ id: 't1', name: 'Bring ropes', done: false }]} onTick={did('Tick')} />
      <Facts facts={[{ name: 'Length', value: '3.4 m' }]} />
      <People who={['sam']} />
      <ActRow><Act main label="Open it" icon="plus" does={() => setOpen(true)} /><Act plain label="Not now" does={did('No')} not="It is dark" /></ActRow>
      <Form fields={[{ id: 'f1', name: 'Words', holds: 'text', required: true, help: 'A few' }, { id: 'f2', name: 'Long words', holds: 'text', long: true }, { id: 'f3', name: 'Many', holds: 'number', unit: 'kg' }, { id: 'f4', name: 'Yes', holds: 'bool' }, { id: 'f5', name: 'A day', holds: 'date' }, { id: 'f6', name: 'A time', holds: 'time' }, { id: 'f7', name: 'Somebody', holds: 'user' }, { id: 'f8', name: 'People', holds: 'users' }, { id: 'f9', name: 'One', holds: 'choice', options: [{ id: 'x', name: 'Ex' }, { id: 'y', name: 'Why' }] }, { id: 'f10', name: 'Some', holds: 'choices', options: [{ id: 'x', name: 'Ex two' }] }]} start={{ f1: 'Hello' }} does="Send the form" onSave={did('Form')} onCancel={did('Cancel')} />
      <Switch name="A switch" note="It is off" on={false} onSwitch={did('Switch')} />
      <OneOf label="Few" options={[{ id: 'o1', name: 'First', note: 'One' }, { id: 'o2', name: 'Second' }]} value="o1" onPick={did('Pick')} />
      <PickDay label="Which day" value="2026-12-24" onPick={did('Day')} />
      <Find label="Look for" value="" onFind={did('Find')} />
      <Nothing title="Nothing here"><Text>Yet</Text></Nothing>
      <Loading />
      {open && <Dialog title="A dialog" onClose={() => setOpen(false)}><Text>Inside it</Text></Dialog>}
    </>
  );
}`;

/** What has to be in sight. */
export const SEEN = ['Seen: nothing', 'a tag', 'on its way', 'The tide is low', 'In a section', 'Two more', 'Rows', 'Starboard', 'Second line', 'At the end', 'Leaking', 'Heron', 'Tern', 'In a cell', 'A group', 'Card one', 'pine', 'Bring ropes', '3.4 m', 'Sam', 'Not now', 'Long words', 'Send the form', 'A switch', 'Second', 'Nothing here', 'Yet'];
