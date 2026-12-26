// The domains of the made-up organization, for trying the screens without a
// server. The driver itself is played by a few lines, as far as screens need.

import type { Change, Manifest, NodeRecord } from '@node-black/client';
import type { PlayedDriver, Seed, World } from '@node-black/client/stand-in';
import type { Hint, MailReply, MailSeen, Need } from '../src/model.ts';
import manifest from './manifest.json' with { type: 'json' };

const DAY = 86_400_000;
type Fields = Record<string, unknown>;
const text = (value: unknown): string => (typeof value === 'string' ? value : '');
const dated = (at: number): string => new Date(at).toISOString().slice(0, 10);
const record = (id: string, name: string, type: string, value: string, more: Fields = {}): NodeRecord => ({ kind: 'record', id, fields: { name, type, value, ...more } as NodeRecord['fields'] });

const DKIM = `v=DKIM1; k=rsa; p=${'MIIBIjANBgkqhkiG9w0BAQEFAAOCAQ8AMIIBCgKCAQEA7'.repeat(8)}`;
const RECORDS: readonly NodeRecord[] = [
  record('r1', '@', 'A', '192.0.2.10', { note: 'The small rented server' }),
  record('r2', '@', 'AAAA', '2001:db8:4::10'),
  record('r3', 'www', 'CNAME', 'tidewater.example'),
  record('r4', '@', 'MX', 'mail.tidewater.example', { priority: 10 }),
  record('r5', 'mail', 'A', '192.0.2.25'),
  record('r6', '@', 'TXT', 'v=spf1 mx -all'),
  record('r7', '_dmarc', 'TXT', 'v=DMARC1; p=quarantine; rua=mailto:post@tidewater.example'),
  record('r8', 'one._domainkey', 'TXT', DKIM),
  record('r9', 'booking', 'CNAME', 'boathouse', { ttl: 300 }),
  record('r10', 'camera', 'A', '192.168.4.20', { note: 'Only in the boathouse' }),
  record('r11', 'old-shop', 'CNAME', 'shops.example', { off: true }),
  record('r12', '@', 'CAA', '0 issue "letsencrypt.org"'),
  record('r13', '_sip._tcp', 'SRV', '5 5060 calls.tidewater.example', { priority: 1 }),
  record('r14', `${'a-very-long-name-that-somebody-really-wanted.'.repeat(4)}lab`, 'TXT', 'It works'),
];
const HINTS: Readonly<Record<string, string>> = {
  r9: 'There is no address for boathouse.tidewater.example here yet. Add an A record for it.',
  r10: '192.168.4.20 only works inside one network, and not from the internet.',
  r13: 'There is no address for calls.tidewater.example here yet. Add an A record for it.',
};
/** What mail needs in a domain, about as the real driver works it out. */
const needsOf = (name: string, host: string, records: readonly NodeRecord[]): Need[] => {
  const at = (front: string, type: string, begin = '') => records.filter((one) => one.kind === 'record' && one.fields.off !== true && one.fields.name === front && one.fields.type === type && text(one.fields.value).toLowerCase().startsWith(begin)).map((one) => text(one.fields.value));
  const need = (id: Need['id'], front: string, type: string, value: string, now: readonly string[], fine = now.length > 0): Need => ({ id, name: front, type, value, state: fine ? 'there' : now.length > 0 ? 'other' : 'missing', now, optional: id === 'reports' });
  const [mx, spf] = [at('@', 'MX'), at('@', 'TXT', 'v=spf1')];
  const ip = text(records.find((one) => one.kind === 'server' && one.fields.ipv4)?.fields.ipv4);
  return [
    need('mx', '@', 'MX', host, mx.map((one) => `10 ${one}`), mx.includes(host)),
    need('address', host.replace(`.${name}`, ''), 'A', ip, at(host.replace(`.${name}`, ''), 'A')),
    need('spf', '@', 'TXT', spf[0]?.replace(/ ([-~]all)$/, ' mx $1') ?? 'v=spf1 mx ~all', spf, spf.some((one) => / mx( |$)/.test(one))),
    need('dkim', 'nodeblack._domainkey', 'TXT', DKIM, at('nodeblack._domainkey', 'TXT')),
    need('dmarc', '_dmarc', 'TXT', 'v=DMARC1; p=quarantine', at('_dmarc', 'TXT')),
    need('reports', '_smtp._tls', 'TXT', `v=TLSRPTv1; rua=mailto:postmaster@${name}`, at('_smtp._tls', 'TXT')),
  ];
};
const server = (id: string, host: string, ip?: string): NodeRecord => ({ kind: 'server', id, fields: { host, ...(ip && { ipv4: ip }) } });

const play = (now: number): PlayedDriver => ({
  manifest: manifest as unknown as Manifest,
  create: ({ input }, { newId }) => {
    const name = text(input.name);
    if (!name.includes('.')) throw Object.assign(new Error('needs an ending'), { problem: { error: 'bad_input', field: 'name', why: 'needs an ending, as in example.org' } });
    return { changes: [{ put: { kind: 'domain', id: 'domain', fields: { name } } }, ...['ns1', 'ns2'].map((host): Change => ({ put: { ...server(newId(), `${host}.${name}`) } }))] };
  },
  act: ({ action, on, input }, { records, newId }) => {
    const domain = records.find((one) => one.kind === 'domain');
    const name = text(domain?.fields.name);
    const clean = (fields: Fields) => Object.fromEntries(Object.entries(fields).filter(([, value]) => value !== null && value !== undefined && value !== '')) as NodeRecord['fields'];
    const wrong = (field: string, why: string): never => { throw Object.assign(new Error(why), { problem: { error: 'bad_input', field, why } }); };
    const read = (fields: Fields): Fields => {
      const [type, value] = [text(fields.type), text(fields.value).trim()];
      if (type === 'A' && !/^\d+(\.\d+){3}$/.test(value)) return wrong('value', 'is not an address such as 192.0.2.1');
      const whole = ['CNAME', 'MX', 'NS'].includes(type) && !value.includes('.') ? `${value}.${name}` : value;
      return clean({ ...fields, name: text(fields.name) || '@', value: whole });
    };
    const why = (fields: Fields): Hint[] => (text(fields.value).startsWith('192.168.') ? [{ on: 'new', id: 'private', why: `${text(fields.value)} only works inside one network, and not from the internet.` }] : []);
    switch (action) {
      case 'hints': {
        const servers = records.filter((one) => one.kind === 'server' && !one.fields.ipv4 && !one.fields.ipv6).map((one): Hint => ({ on: one.id, id: 'no_address', why: `${text(one.fields.host)} is a name in this domain, so nobody can find it without its address.` }));
        const answers_at = name === 'tidewater.example' ? '192.0.2.10:53' : null;
        if (!input.type) return { reply: { hints: records.flatMap((one): Hint[] => (HINTS[one.id] ? [{ on: one.id, id: 'odd', why: HINTS[one.id]! }] : [])), servers, would: null, answers_at } };
        const would = read(input);
        return { reply: { hints: why(would), servers, would, answers_at } };
      }
      case 'add': { const id = newId(); const fields = read(input); return { changes: [{ put: { kind: 'record', id, fields: fields as NodeRecord['fields'] } }], said: 'added {what}', values: { what: `${text(fields.name)} (${text(fields.type)})` }, reply: { id, hints: why(fields) } }; }
      case 'change': return { changes: [{ put: { ...on!, fields: read({ ...on!.fields, ...input, off: input.off === true ? true : input.off === false ? null : on!.fields.off }) as NodeRecord['fields'] } }], said: 'changed {what}', values: { what: text(on!.fields.name) } };
      case 'remove': { const ids = [on!.id, ...((input.also as string[] | undefined) ?? [])]; return { changes: ids.map((id): Change => ({ remove: { kind: 'record', id } })), said: 'removed {count} records', values: { count: ids.length } }; }
      case 'save_server': { const id = text(input.id) || newId(); return { changes: [{ put: { kind: 'server', id, fields: clean({ host: input.host, ipv4: input.ipv4, ipv6: input.ipv6 }) } }], said: 'changed the name server {host}', values: { host: input.host } }; }
      case 'remove_server': return { changes: [{ remove: { kind: 'server', id: on!.id } }], said: 'removed a name server' };
      case 'details': return { changes: [{ put: { ...domain!, fields: clean({ ...domain!.fields, ...input }) } }], said: 'changed the details of {name}', values: { name } };
      case 'look': { const seen = { at: now, state: 'others', servers: [{ host: 'ns.old-registrar.example', state: 'not_ours', addresses: [] }], serial: null }; return { changes: [{ put: { ...domain!, fields: { ...domain!.fields, seen } as unknown as NodeRecord['fields'] } }], said: 'checked what the world sees of {name}', values: { name }, reply: seen }; }
      case 'ask_registry': { const runs_out = dated(now + 200 * DAY); return { changes: [{ put: { ...domain!, fields: { ...domain!.fields, runs_out } } }], said: 'asked the registry', reply: { runs_out, registrar: null } }; }
      case 'share_zone': return { changes: [{ put: { kind: 'reader', id: newId(), fields: { address: text(input.address) } } }, { put: { ...domain!, fields: { ...domain!.fields, key_name: text(input.key_name) || text(domain!.fields.key_name) } } }], said: 'let {address} fetch it', values: { address: input.address } };
      case 'mail': {
        const post = domain?.fields.mail as Fields | undefined;
        const host = text(post?.host) || null;
        const reply: MailReply = {
          name, on: post !== undefined, elsewhere: domain?.fields.from !== undefined, host, sending: Object.fromEntries(Object.entries(post ?? {}).filter(([id]) => id !== 'host')) as MailReply['sending'], relay_password: post?.relay_host !== undefined,
          needs: host ? needsOf(name, host, records) : [], listens_at: name === 'tidewater.example' ? '192.0.2.25:25' : null, calls_itself: name === 'tidewater.example' ? 'mail.tidewater.example' : null,
        };
        return { reply };
      }
      case 'add_address': {
        const front = text(input.name).trim().toLowerCase().replace(`@${name}`, '');
        const address = `${front}@${name}`;
        if (!/^(\*|[a-z0-9._'-]+)$/.test(front)) return wrong('name', 'has only letters, digits, dots and dashes, as in sam.reed');
        if (records.some((one) => one.fields.address === address)) return wrong('name', `is taken: ${address}`);
        const post = (domain!.fields.mail as Fields | undefined) ?? { host: `mail.${name}` };
        return {
          changes: [{ put: { ...domain!, fields: { ...domain!.fields, mail: post } as unknown as NodeRecord['fields'] } }, { put: { kind: 'address', id: newId(), fields: { address, to: text(input.to) } } }],
          said: 'led {address} to an inbox', values: { address }, reply: { address, records_missing: needsOf(name, text(post.host), records).filter((one) => one.state !== 'there' && !one.optional).length },
        };
      }
      case 'change_address': return { changes: [{ put: { ...on!, fields: { ...on!.fields, to: text(input.to) } } }], said: 'led {address} to an inbox', values: { address: on!.fields.address } };
      case 'remove_address': return { changes: [{ remove: { kind: 'address', id: on!.id } }], said: 'removed {address}', values: { address: on!.fields.address } };
      case 'mail_off': { const { mail: _, ...rest } = domain!.fields; return { changes: [{ put: { ...domain!, fields: rest } }], said: 'turned off mail for {name}', values: { name } }; }
      case 'mail_settings': { const post = clean({ ...(domain!.fields.mail as Fields | undefined), ...input, relay_password: null }); return { changes: [{ put: { ...domain!, fields: { ...domain!.fields, mail: post } as unknown as NodeRecord['fields'] } }], said: 'changed how the mail of {name} goes out', values: { name } }; }
      case 'mail_records': {
        const host = text((domain!.fields.mail as Fields | undefined)?.host);
        const only = input.only as string[] | undefined;
        const wanted = needsOf(name, host, records).filter((one) => (only ? only.includes(one.id) : !one.optional) && (one.state === 'missing' || (one.state === 'other' && input.replace === true)));
        const changes = wanted.flatMap((one): Change[] => [
          ...(one.state === 'other' ? records.filter((old) => old.fields.name === one.name && old.fields.type === one.type && one.now.some((now) => now.endsWith(text(old.fields.value)))).map((old): Change => ({ put: { ...old, fields: { ...old.fields, off: true } } })) : []),
          { put: record(newId(), one.name, one.type, one.value || text(input.ipv4), one.id === 'mx' ? { priority: 10 } : {}) },
        ]);
        return { changes, said: 'added {count} records for mail', values: { count: wanted.length }, reply: { added: wanted.length, left: [] } };
      }
      case 'look_at_mail': {
        const sees: MailSeen[] = [{ id: 'mx', state: 'fine', sees: ['10 mail.tidewater.example'] }, { id: 'address', state: 'fine', sees: ['192.0.2.25'] }, { id: 'back', state: 'missing', sees: [] }, { id: 'spf', state: 'fine', sees: ['v=spf1 mx -all'] }, { id: 'dkim', state: 'missing', sees: [] }, { id: 'dmarc', state: 'other', sees: ['v=DMARC1; p=none'] }];
        return { reply: { sees } };
      }
      case 'drop_reader': return { changes: [{ remove: { kind: 'reader', id: on!.id } }], said: 'stopped telling it' };
      default: return {};
    }
  },
});

/** Adds three domains: one that is in use, one that is new, and a copy. */
export const withDomains = (now: number) => (world: World): World => {
  const status = (days?: number): Seed['status'] => ({ health: 'fine', stats: [{ id: 'records', name: 'Records', count: RECORDS.length }, ...(days === undefined ? [] : [{ id: 'days', name: 'Days', count: days }])] });
  const domain = (fields: Fields): NodeRecord => ({ kind: 'domain', id: 'domain', fields: fields as NodeRecord['fields'] });
  const fine = (host: string, address: string) => ({ host, state: 'fine', addresses: [address] });
  const nodes: Seed[] = [
    {
      id: 'domain', name: 'tidewater.example', kind: 'domain', parent: 'top', by: 'dana', at: now - 3 * DAY, status: status(23),
      records: [
        domain({ name: 'tidewater.example', registrar: 'Names and Sons', manage: 'https://names.example/domains', runs_out: dated(now + 23 * DAY), cost: 12.5, currency: 'EUR', contact: 'post@tidewater.example', key_name: 'boathouse-second', mail: { host: 'mail.tidewater.example' }, seen: { at: now - 2 * DAY, state: 'ours', servers: [fine('ns1.tidewater.example', '192.0.2.10'), fine('ns2.tidewater.example', '198.51.100.7')], serial: 1_798_000_000 } }),
        server('s1', 'ns1.tidewater.example', '192.0.2.10'), server('s2', 'ns2.tidewater.example', '198.51.100.7'),
        { kind: 'reader', id: 'd1', fields: { address: '198.51.100.7', told: now - 3 * DAY } },
        ...['support', 'boats', '*'].map((front, i): NodeRecord => ({ kind: 'address', id: `a${i}`, fields: { address: `${front}@tidewater.example`, to: 'node:support' } })),
        { kind: 'address', id: 'a9', fields: { address: 'harbor.master.who.has.a.long.name@tidewater.example', to: 'node:gone' } },
        ...RECORDS,
      ],
    },
    { id: 'new-domain', name: 'plover.example', kind: 'domain', parent: 'projects', by: 'dana', at: now - DAY, status: status(), records: [domain({ name: 'plover.example' }), server('s1', 'ns1.plover.example'), server('s2', 'ns2.plover.example')] },
    { id: 'copied-domain', name: 'harbor.example', kind: 'domain', parent: 'projects', by: 'dana', at: now - DAY, status: { health: { stuck: { why: '203.0.113.9 is not answering.', fix: null } }, stats: [] }, records: [domain({ name: 'harbor.example', from: '203.0.113.9', key_name: 'harbor', fetched: now - DAY, problem: '203.0.113.9 is not answering.' }), record('r1', '@', 'A', '203.0.113.20'), record('r2', '@', 'NS', 'ns1.harbor.example')] },
  ];
  return { ...world, nodes: [...world.nodes, ...nodes], drivers: [...world.drivers, play(now)] };
};
