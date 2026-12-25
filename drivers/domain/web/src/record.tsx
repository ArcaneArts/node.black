// Writing one record. What is probably a mistake is said while it is written, and
// saved anyway if somebody wants that.

import { type Entry, useAsk, useClient } from '@node-black/client';
import { Dialog, type Field, Form, say, show, Strip, Strong, Text, type Values } from '@node-black/ui';
import { useEffect, useMemo, useState } from 'react';
import { wrongIn } from './make.tsx';
import { type Hints, type Line, wholeName } from './model.ts';

/** What each type is for, and what its value looks like. */
const TYPES: Readonly<Record<string, { note: string; value: string; example: string; long?: true }>> = {
  A: { note: 'The IPv4 address of a server', value: 'Address', example: '192.0.2.1' },
  AAAA: { note: 'The IPv6 address of a server', value: 'Address', example: '2001:db8::1' },
  CNAME: { note: 'Another name for something', value: 'Leads to', example: 'www.example.org' },
  MX: { note: 'Who takes the mail', value: 'Mail server', example: 'mail.example.org' },
  TXT: { note: 'A text, often to prove something', value: 'Text', example: 'v=spf1 mx -all', long: true },
  SRV: { note: 'Where a service is: weight, port, name', value: 'Weight, port and name', example: '5 5060 calls.example.org' },
  CAA: { note: 'Who may give out certificates', value: 'Rule', example: '0 issue "letsencrypt.org"' },
  NS: { note: 'Who looks after a part of it', value: 'Name server', example: 'ns1.example.org' },
  PTR: { note: 'The name of an address', value: 'Name', example: 'server.example.org' },
  TLSA: { note: 'Which certificate a server has', value: 'Certificate', example: '3 1 1 0d6f…' },
  SSHFP: { note: 'Which SSH key a server has', value: 'Key', example: '4 2 123…' },
  HTTPS: { note: 'How to reach a website', value: 'Way', example: '1 . alpn=h2' },
  SVCB: { note: 'How to reach a service', value: 'Way', example: '1 . port=8443' },
  NAPTR: { note: 'How to turn a name into another', value: 'Rule', example: '10 100 "s" "SIP+D2U" "" _sip._udp.example.org' },
  DS: { note: 'The signature of a part of it', value: 'Signature', example: '12345 13 2 1a2b…' },
};
const NUMBERED = ['MX', 'SRV'];
/** `usual` is what the whole domain has. */
const TIMES = ['usual', '300', '3600', '86400'];
const NAMES: Readonly<Record<string, string>> = { usual: 'As everything else', 300: '5 minutes', 3600: '1 hour', 86400: '1 day' };

export function askRecord(node: Entry, domain: string, line?: Line): void {
  show((close) => <Record node={node} domain={domain} line={line} onClose={close} />);
}

const inputOf = (values: Values): { [key: string]: unknown } => ({
  name: values.name ?? '', type: values.type, value: values.value ?? '', note: values.note || null,
  priority: NUMBERED.includes(String(values.type)) && typeof values.priority === 'number' ? values.priority : null,
  ttl: values.ttl && values.ttl !== 'usual' ? Number(values.ttl) : null,
});

function Record({ node, domain, line, onClose }: { node: Entry; domain: string; line: Line | undefined; onClose: () => void }) {
  const client = useClient();
  const start: Values = line ? { ...line, name: line.name === '@' ? '' : line.name, ttl: line.ttl === undefined ? 'usual' : String(line.ttl) } : { type: 'A', ttl: 'usual' };
  const [values, setValues] = useState(start);
  const type = TYPES[String(values.type)] ?? TYPES.A!;
  const times = TIMES.includes(String(values.ttl)) ? TIMES : [...TIMES, String(values.ttl)];
  const fields: Field[] = [
    { id: 'type', name: 'Type', holds: { one_of: Object.keys(TYPES) }, required: true, options: TYPES },
    { id: 'name', name: 'Name', holds: 'text', example: 'www', help: `Before .${domain}. Empty for the domain itself.` },
    { id: 'value', name: type.value, holds: 'text', required: true, example: type.example, long: type.long },
    { id: 'priority', name: 'Priority', holds: 'number', example: '10', help: 'The lowest is tried first.', when: (now) => NUMBERED.includes(String(now.type)) },
    { id: 'ttl', name: 'Others keep it for', holds: { one_of: times }, required: true, options: Object.fromEntries(times.map((one) => [one, { name: NAMES[one] ?? `${one} seconds` }])) },
    { id: 'note', name: 'Note', holds: 'text' },
  ];
  return (
    <Dialog title={line ? 'Change a record' : 'Add a record'} stays onClose={onClose}>
      <Form
        fields={fields} start={start} does={line ? 'Save' : 'Add the record'} onCancel={onClose} onChange={setValues}
        onSave={async (now) => {
          const it = client.do('call', { ref: node.ref, action: line ? 'change' : 'add', on: line?.id ?? null, input: inputOf(now) }, { quiet: true });
          try {
            await it.done;
          } catch (e) {
            return wrongIn(e, fields);
          }
          onClose();
          say(line ? 'Saved' : 'Added. Others see it within an hour, and often sooner.', it.undo);
          return undefined;
        }}
      >
        <Meant node={node} domain={domain} values={values} id={line?.id} />
      </Form>
    </Dialog>
  );
}

/** What will be saved, and what is odd about it. Asked once somebody stops
 * typing. */
function Meant({ node, domain, values, id }: { node: Entry; domain: string; values: Values; id: string | undefined }) {
  const [asked, setAsked] = useState<Values | null>(null);
  useEffect(() => {
    const later = setTimeout(() => setAsked(String(values.value ?? '').trim() ? values : null), 350);
    return () => clearTimeout(later);
  }, [values]);
  const input = useMemo(() => (asked ? { ref: node.ref, action: 'hints', input: { ...inputOf(asked), ...(id && { id }) } } : null), [asked, node.ref, id]);
  const { data, error } = useAsk('call', input);
  if (!asked || error) return null;
  const { hints = [], would } = (data?.reply ?? {}) as Partial<Hints>;
  if (!would) return null;
  return (
    <>
      <Text quiet small><Strong>{wholeName(would.name ?? '@', domain)}</Strong>{` ${String(asked.type)} ${would.priority === undefined ? '' : `${would.priority} `}${would.value ?? ''}`}</Text>
      {hints.map((one) => <Strip key={one.id}>{one.why}</Strip>)}
    </>
  );
}
