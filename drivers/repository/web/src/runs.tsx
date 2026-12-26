// Workflows and their runs, and how they are set up.

import { go } from '@node-black/app';
import { type Entry, useClient, useRecords } from '@node-black/client';
import { Act, ActRow, Ago, Browse, type Column, Dialog, Form, Go, Headline, List, Loading, Nothing, OneOf, type Row, Section, say, show, Status, Strip, Text, type Thing, usePerson, useWords, type Value } from '@node-black/ui';
import { CirclePlay, KeyRound, Plus, Settings2, TriangleAlert, Workflow as WorkflowIcon } from 'lucide-react';
import { useCallback, useMemo, useState } from 'react';
import { type Branch, short, useLook } from './data.ts';
import { usePlaces } from './places.ts';
import { ICONS, useRunActs } from './run.tsx';
import { eventOf, imagesAs, imagesIn, type Input, liveOf, type Run, runOf, took, type Workflow } from './runs-model.ts';

const PAGE = 50;
type Setup = { on: boolean; github: boolean; called: string; cores: number; images: string };

function useSetup(node: Entry): { setup: Setup; loading: boolean } {
  const { records, loading } = useRecords(node.ref, { kind: 'runs', limit: 1 });
  const it = records[0]?.fields;
  const setup = useMemo(() => ({ on: it?.on === true, github: it?.github === true, called: typeof it?.called === 'string' ? it.called : '', cores: Number(it?.cores ?? 2), images: imagesAs(it?.images) }), [it]);
  return { setup, loading };
}

/** Says what is wrong next to its field, with everything still there. */
async function attempt(done: Promise<unknown>, close: () => void, said: string, fields: readonly string[]): Promise<Record<string, string> | undefined> {
  try {
    await done;
    close();
    say(said);
    return undefined;
  } catch (e) {
    const field = typeof e === 'object' && e !== null && 'wrong' in e ? String((e.wrong as { field?: unknown }).field ?? '') : '';
    return { [fields.includes(field) ? field : '']: e instanceof Error ? e.message : String(e) };
  }
}

export function Runs({ node, branches, main }: { node: Entry; branches: readonly Branch[]; main: string }) {
  const places = usePlaces(node);
  const { setup, loading } = useSetup(node);
  const { data, error } = useLook<{ workflows: Workflow[] }>(node.ref, 'workflows', {});
  if (error) return <Nothing title="The workflows cannot be read">{error.message}</Nothing>;
  if (loading || !data) return <Loading />;
  if (places.isSetup) return <SetupPage node={node} setup={setup} workflows={data.workflows} main={main} />;
  if (!setup.on) return <Off node={node} setup={setup} workflows={data.workflows} />;
  return <All node={node} branches={branches} main={main} workflows={data.workflows} />;
}

/** Nothing runs yet. What there is, and what of it would be different here, is shown
 * before anybody turns it on. */
function Off({ node, setup, workflows }: { node: Entry; setup: Setup; workflows: readonly Workflow[] }) {
  const client = useClient();
  const on = { label: 'Turn on', icon: CirclePlay, not: () => (node.level === 'admin' ? undefined : 'Needs Admin'), does: () => askSetup(client, node, { ...setup, on: true }) };
  if (workflows.length === 0) return <Nothing title="Workflows do not run here" icon={WorkflowIcon} act={on}>Put one in .github/workflows, written for GitHub Actions, and it can run on computers of yours.</Nothing>;
  return (
    <>
      <Headline>Workflows do not run here. These were written for GitHub Actions, and can run on computers of yours.</Headline>
      <ActRow><Act main do={on} /></ActRow>
      <Files node={node} workflows={workflows} />
    </>
  );
}

/** The files, what starts each, and what of them will not happen. */
function Files({ node, workflows, main }: { node: Entry; workflows: readonly Workflow[]; main?: string }) {
  const places = usePlaces(node);
  return (
    <Section title="Workflows">
      <List
        label="Workflows" few={20}
        rows={workflows.map((one): Row => {
          const stops = one.notes.some((note) => note.stops);
          return {
            id: one.path, name: one.name, icon: stops ? TriangleAlert : WorkflowIcon,
            note: one.on.length > 0 ? `Runs because of ${[...new Set(one.on.map(eventOf))].join(', ')}` : one.path,
            ...(stops ? { live: { tone: 'trouble' as const, text: 'Cannot run' } } : one.notes.length > 0 && { end: `${one.notes.length} ${one.notes.length === 1 ? 'thing' : 'things'} to know` }),
          };
        })}
        unfold={(row) => {
          const one = workflows.find((it) => it.path === row.id);
          if (!one) return null;
          return (
            <>
              {one.notes.length === 0 ? <Text quiet>All of it is known here.</Text>
                : one.notes.map((note) => <Text key={`${note.line} ${note.job ?? ''} ${note.text}`} quiet={!note.stops}>Line {note.line}{note.job ? `, ${note.job}` : ''}: {note.text}.</Text>)}
              <Text small><Go to={places.to({ name: main ?? places.at ?? 'main', path: one.path })}>{one.path}</Go></Text>
            </>
          );
        }}
      />
    </Section>
  );
}

const COLUMNS: readonly Column<Run>[] = [
  { id: 'state', name: 'State', matters: 9, of: (one) => <Status live={liveOf(one.state)} /> },
  { id: 'workflow', name: 'Workflow', matters: 8, of: (one) => one.name },
  { id: 'branch', name: 'Branch', matters: 3, of: (one) => one.branch || short(one.commit) },
  { id: 'took', name: 'Took', size: 'number', matters: 0, of: (one) => (one.began !== null && one.ended !== null ? took(one.began, one.ended) : '') },
  { id: 'when', name: 'When', size: 'short', matters: 4, of: (one) => <Ago at={one.at} /> },
];

function All({ node, branches, main, workflows }: { node: Entry; branches: readonly Branch[]; main: string; workflows: readonly Workflow[] }) {
  const client = useClient();
  const places = usePlaces(node);
  const { ago } = useWords();
  const its = useRunActs(node);
  const [which, setWhich] = useState('');
  const [limit, setLimit] = useState(PAGE);
  const { records, more, loading } = useRecords(node.ref, { kind: 'run', ...(which && { only: [{ field: 'path', is: 'equal', value: which }] }), sort: [{ field: 'number', down: true }], limit });
  const runs = useMemo(() => records.map(runOf), [records]);
  const draw = useCallback((one: Run): Thing => ({ id: one.id, name: one.title, icon: ICONS[one.state], live: { ...liveOf(one.state), text: `${liveOf(one.state).text}, ${one.name} on ${one.branch || short(one.commit)}` }, note: ago(one.at) }), [ago]);
  const byHand = workflows.filter((one) => one.by_hand && !one.notes.some((note) => note.stops));
  const wrong = workflows.filter((one) => one.notes.some((note) => note.stops));
  return (
    <>
      <ActRow>
        {workflows.length > 1 && workflows.length <= 4 && <OneOf label="Which" value={which} onPick={(to) => { setWhich(to); setLimit(PAGE); }} options={[{ id: '', name: 'All' }, ...workflows.map((one) => ({ id: one.path, name: one.name }))]} />}
        {byHand.length > 0 && <Act do={{ label: 'Run one', icon: CirclePlay, not: () => (node.level === 'read' ? 'Needs Write' : undefined), does: () => askRun(client, node, byHand, branches, main, (id) => go(places.toRun(id))) }} />}
        <Act do={{ label: 'Set up', icon: Settings2, does: () => go(places.toSetup) }} />
      </ActRow>
      {wrong.length > 0 && <Strip tone="attention" title={wrong.length === 1 ? `${wrong[0]?.name} cannot run.` : `${wrong.length} workflows cannot run.`} act={{ label: 'See why', does: () => go(places.toSetup) }} />}
      {loading ? <Loading /> : runs.length === 0 ? <Nothing title="Nothing ran yet" icon={CirclePlay}>The next push starts whatever waits for one.</Nothing>
        : <Browse label="Runs" things={runs} draw={draw} columns={COLUMNS} acts={[its.stop, its.again, its.failed]} onOpen={(one) => go(places.toRun(one.id))} {...(more && { onEnd: () => setLimit(limit + PAGE) })} />}
    </>
  );
}

/** Asks what a workflow wants to know, and starts it. */
function askRun(client: ReturnType<typeof useClient>, node: Entry, workflows: readonly Workflow[], branches: readonly Branch[], main: string, then: (id: string) => void): void {
  const first = workflows[0] as Workflow;
  const nameOf = (path: string, input: Input) => `${path} ${input.name}`;
  const fields = workflows.flatMap((one) => one.inputs.map((input) => ({
    id: nameOf(one.path, input), name: input.about || input.name, required: input.required && input.default === null,
    holds: input.kind === 'boolean' ? 'bool' as const : input.kind === 'number' ? 'number' as const : input.kind === 'choice' ? { one_of: input.options } : 'text' as const,
    when: (values: Readonly<Record<string, Value | undefined>>) => (values.path ?? first.path) === one.path,
  })));
  const start = Object.fromEntries(workflows.flatMap((one) => one.inputs.flatMap((input) => (input.default === null || input.default === undefined ? [] : [[nameOf(one.path, input), input.default as Value]]))));
  show((close) => (
    <Dialog title="Run a workflow" onClose={close} stays>
      <Form
        does="Run" onCancel={close} start={{ path: first.path, at: main, ...start }}
        fields={[
          ...(workflows.length > 1 ? [{ id: 'path', name: 'Workflow', holds: { one_of: workflows.map((one) => one.path) }, options: Object.fromEntries(workflows.map((one) => [one.path, { name: one.name }])), required: true }] : []),
          { id: 'at', name: 'Branch', holds: { one_of: branches.map((one) => one.name) }, required: true },
          ...fields,
        ]}
        onSave={async (values) => {
          const path = String(values.path ?? first.path);
          const one = workflows.find((it) => it.path === path) ?? first;
          const inputs = Object.fromEntries(one.inputs.flatMap((input) => { const value = values[nameOf(one.path, input)]; return value === undefined || value === null || value === '' ? [] : [[input.name, value]]; }));
          const doing = client.do('call', { ref: node.ref, action: 'run_workflow', input: { path, at: values.at, inputs } }, { quiet: true }).done;
          return attempt(doing.then(({ reply }) => then(String((reply as { id: string }).id))), close, `${one.name} runs`, ['path', 'at']);
        }}
      />
    </Dialog>
  ));
}

function askSetup(client: ReturnType<typeof useClient>, node: Entry, start: Setup): void {
  show((close) => (
    <Dialog title="How workflows run here" onClose={close} stays>
      <Form
        does="Save" onCancel={close} start={start as unknown as Record<string, Value>}
        fields={[
          { id: 'on', name: 'Run workflows', holds: 'bool', help: 'From then on every push runs what waits for one. What is there by now starts nothing.' },
          { id: 'github', name: 'Get ready-made steps from GitHub', holds: 'bool', help: 'Steps such as actions/setup-node are code of other people. Each stays at the version it had the first time.' },
          { id: 'cores', name: 'Cores for each job in a container', holds: 'number' },
          { id: 'called', name: 'What it is called at GitHub', holds: 'text', example: 'owner/name', help: 'Some workflows only run where they are at home.' },
          { id: 'images', name: 'Images for machines of GitHub', holds: 'text', long: true, example: 'ubuntu-latest = my/image:1' },
        ]}
        onSave={(values) => attempt(client.do('call', { ref: node.ref, action: 'set_runs', input: { on: values.on === true, github: values.github === true, cores: Number(values.cores ?? 2) || 2, called: String(values.called ?? ''), images: imagesIn(String(values.images ?? '')) } }, { quiet: true }).done, close, 'Saved', ['called', 'images', 'cores'])}
      />
    </Dialog>
  ));
}

function SetupPage({ node, setup, workflows, main }: { node: Entry; setup: Setup; workflows: readonly Workflow[]; main: string }) {
  const client = useClient();
  const places = usePlaces(node);
  const { ago } = useWords();
  const admin = () => (node.level === 'admin' ? undefined : 'Needs Admin');
  const write = () => (node.level === 'read' ? 'Needs Write' : undefined);
  const secrets = useRecords(node.ref, { kind: 'run_secret', sort: [{ field: 'name' }], limit: 500 }).records;
  const variables = useRecords(node.ref, { kind: 'run_variable', sort: [{ field: 'name' }], limit: 500 }).records;
  const pins = useRecords(node.ref, { kind: 'run_action', sort: [{ field: 'project' }], limit: 500 }).records;
  const times = useRecords(node.ref, { kind: 'run_times', limit: 100 }).records;
  const on = (action: string, said: string) => (row: Row) => { client.do('call', { ref: node.ref, action, on: row.id, input: {} }).done.then(() => say(said), () => {}); };
  return (
    <>
      <ActRow><Act do={{ label: 'Back to the runs', does: () => go(places.home('runs')) }} /></ActRow>
      <Section title="How they run" act={<Act plain do={{ label: 'Change', not: admin, does: () => askSetup(client, node, setup) }} />}>
        <Text>{setup.on ? 'Workflows run after every push that they wait for.' : 'Workflows are off.'} {setup.github ? 'Ready-made steps come from GitHub, each at the version it had the first time.' : 'Nothing is taken from GitHub.'}</Text>
        <Text quiet>A job in a container goes to any computer that runs some, and gets {setup.cores} {setup.cores === 1 ? 'core' : 'cores'}. One that wants a computer itself only goes where that computer allows it.</Text>
      </Section>
      <Files node={node} workflows={workflows} main={main} />
      <Section title="Secrets" act={<Act plain do={{ label: 'Add', icon: Plus, not: admin, does: () => askSecret(client, node, main) }} />}>
        {secrets.length === 0 ? <Text quiet>None. A secret goes to runs on the branches that it names, and never shows in what they print.</Text>
          : <List label="Secrets" few={20} rows={secrets.map(({ id, fields }): Row => ({ id, name: String(fields.name), icon: KeyRound, note: `For ${branchesOf(fields.branches, main)}`, end: typeof fields.at === 'number' ? ago(fields.at) : undefined }))} acts={[{ id: 'secret.change', label: 'Change', not: admin, does: (row) => askSecret(client, node, main, row.name) }, { id: 'secret.remove', label: 'Remove', not: admin, does: on('remove_secret', 'Removed') }]} />}
      </Section>
      <Section title="Variables" act={<Act plain do={{ label: 'Add', icon: Plus, not: write, does: () => askVariable(client, node) }} />}>
        {variables.length === 0 ? <Text quiet>None. Everybody who can open this can read them.</Text>
          : <List label="Variables" few={20} rows={variables.map(({ id, fields }): Row => ({ id, name: String(fields.name), note: String(fields.value ?? '') }))} acts={[{ id: 'variable.change', label: 'Change', not: write, does: (row) => askVariable(client, node, row.name, String(variables.find((one) => one.id === row.id)?.fields.value ?? '')) }, { id: 'variable.remove', label: 'Remove', not: write, does: on('remove_variable', 'Removed') }]} />}
      </Section>
      {times.length > 0 && <Section title="By the clock"><Times times={times.map(({ id, fields }) => ({ id, path: String(fields.path), who: String(fields.who), next: typeof fields.next === 'number' ? fields.next : null }))} not={write} onKeep={on('keep_times', 'From now on it runs for you')} /></Section>}
      {pins.length > 0 && (
        <Section title="Steps from GitHub">
          <List label="Steps from GitHub" few={20} rows={pins.map(({ id, fields }): Row => ({ id, name: `${String(fields.project)}@${String(fields.at)}`, note: `At ${short(String(fields.commit))} since ${ago(Number(fields.when ?? 0))}` }))} acts={[{ id: 'pin.update', label: 'Take the newest next time', not: admin, does: on('update_step', 'The next run gets the newest') }]} />
        </Section>
      )}
    </>
  );
}

const branchesOf = (value: unknown, main: string): string => {
  const all = Array.isArray(value) ? value.map(String) : [];
  return all.length === 0 ? main : all.includes('*') ? 'every branch and tag' : all.join(', ');
};

function Times({ times, not, onKeep }: { times: readonly { id: string; path: string; who: string; next: number | null }[]; not: () => string | undefined; onKeep: (row: Row) => void }) {
  const client = useClient();
  return <>{times.map((one) => <Time key={one.id} it={one} late={one.next !== null && one.next < client.now() - 10 * 60_000} not={one.who === client.me ? () => 'It is yours' : not} onKeep={onKeep} />)}</>;
}

function Time({ it, late, not, onKeep }: { it: { id: string; path: string; who: string; next: number | null }; late: boolean; not: () => string | undefined; onKeep: (row: Row) => void }) {
  const { ago } = useWords();
  const who = usePerson(it.who).name;
  const note = it.next === null ? 'Its time never comes' : late ? `Nothing ran ${ago(it.next)}. ${who} may have no Write here any more` : `Runs ${ago(it.next)}, for ${who}`;
  return <List label={it.path} rows={[{ id: it.id, name: it.path.slice(it.path.lastIndexOf('/') + 1), note, ...(late && { live: { tone: 'attention' as const, text: 'Late' } }) }]} acts={[{ id: 'times.keep', label: 'Take over', not, does: onKeep }]} />;
}

function askSecret(client: ReturnType<typeof useClient>, node: Entry, main: string, name = ''): void {
  show((close) => (
    <Dialog title={name ? `Change ${name}` : 'Add a secret'} onClose={close} stays>
      <Form
        does="Save" onCancel={close} start={{ name }}
        fields={[
          { id: 'name', name: 'Name', holds: 'text', required: true, example: 'NPM_TOKEN', locked: name !== '' },
          { id: 'value', name: 'Value', holds: 'secret', required: true, help: 'Nobody sees it again, and neither will you.' },
          { id: 'branches', name: 'Branches', holds: 'text', example: `${main}, release/*`, help: `Only runs on these get it. Left empty, that is ${main}. A star is for all of them, and then whoever can push can read it.` },
        ]}
        onSave={(values) => attempt(client.do('call', { ref: node.ref, action: 'set_secret', input: { name: values.name, value: values.value, branches: String(values.branches ?? '').split(',').map((one) => one.trim()).filter(Boolean) } }, { quiet: true }).done, close, 'Saved', ['name', 'value'])}
      />
    </Dialog>
  ));
}

function askVariable(client: ReturnType<typeof useClient>, node: Entry, name = '', value = ''): void {
  show((close) => (
    <Dialog title={name ? `Change ${name}` : 'Add a variable'} onClose={close}>
      <Form
        does="Save" onCancel={close} start={{ name, value }}
        fields={[{ id: 'name', name: 'Name', holds: 'text', required: true, locked: name !== '' }, { id: 'value', name: 'Value', holds: 'text' }]}
        onSave={(values) => attempt(client.do('call', { ref: node.ref, action: 'set_variable', input: { name: values.name, value: values.value ?? '' } }, { quiet: true }).done, close, 'Saved', ['name'])}
      />
    </Dialog>
  ));
}
