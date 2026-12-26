// The history of a made-up repository: a small program that books boats.

const MINUTE = 60_000;
const HOUR = 60 * MINUTE;
const DAY = 24 * HOUR;

export interface Made {
  /** Turned into the forty letters of a commit. */
  id: string;
  after?: string[];
  who: string;
  /** How long before now. */
  ago: number;
  title: string;
  body?: string;
  /** What each file says after it. Null for one that is gone. */
  files: Readonly<Record<string, string | null>>;
}

const README = `# Harbor

Books boats for the boathouse. It knows the tides, so nobody gets a boat that would lie on the mud.

![The harbor](docs/harbor.svg)

## Start it

\`\`\`sh
cargo run -- --port 8080
\`\`\`

Then open the [handbook](docs/handbook.md). What we know about the water is in [the tide table](docs/tide%20table%2C%202027%20%26%20later.md).

| Pier | Boats | Deep enough |
| --- | --- | --- |
| North | 4 | Always |
| South | 7 | Three hours around high water |

- [x] Bookings
- [x] Tides
- [ ] Paying for a boat
`;

const MAIN = `use std::net::SocketAddr;

mod harbor;
mod tide;

/// Starts the server and waits for somebody who wants a boat.
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let port = std::env::args().nth(2).map_or(Ok(8080), |port| port.parse())?;
    let boats = harbor::boats();
    println!("{} boats are free", boats.len());
    let address = SocketAddr::from(([127, 0, 0, 1], port));
    harbor::serve(address, boats)
}
`;
const FIRST_MAIN = `fn main() {
    let boats = harbor::boats();
    println!("{} boats are free", boats.len());
}
`;

const HARBOR = `//! The boats, and who has them.

use crate::tide;
use std::collections::BTreeMap;

/// A boat that people can book.
#[derive(Debug, Clone)]
pub struct Boat {
    pub name: String,
    pub seats: u8,
    /// How much water it needs, in centimeters.
    pub depth: u16,
}

/// Every boat that is not out right now.
pub fn boats() -> Vec<Boat> {
    let mut all = vec![
        Boat { name: "Gannet".into(), seats: 4, depth: 60 },
        Boat { name: "Tern".into(), seats: 2, depth: 35 },
        Boat { name: "Old Mary".into(), seats: 9, depth: 140 },
    ];
    // Old Mary only goes out when there is enough water for her.
    all.retain(|boat| tide::now() >= boat.depth);
    all
}

/// How many seats there are on each pier.
pub fn seats(boats: &[(String, Boat)]) -> BTreeMap<&str, u32> {
    let mut out = BTreeMap::new();
    for (pier, boat) in boats {
        *out.entry(pier.as_str()).or_default() += u32::from(boat.seats);
    }
    out
}
`;
const FIRST_HARBOR = `pub fn boats() -> Vec<Boat> {
    Vec::new()
}
`;

const TIDE = `/// How deep the water is at the south pier, in centimeters.
pub fn now() -> u16 {
    90
}
`;
const BETTER_TIDE = `use std::f64::consts::TAU;
use std::time::{SystemTime, UNIX_EPOCH};

/// From one high water to the next, in seconds.
const BETWEEN: f64 = 44_714.0;

/// How deep the water is at the south pier, in centimeters.
pub fn now() -> u16 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    let turn = since.as_secs_f64() / BETWEEN * TAU;
    (90.0 + 70.0 * turn.cos()) as u16
}
`;

const PICTURE = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 640 240"><rect width="640" height="240" fill="#a9c4d6"/><rect y="150" width="640" height="90" fill="#3f6f8c"/><path d="M250 150h140l-24 34H276z" fill="#8c4a34"/><path d="M318 60v84h-54zM326 76v68h42z" fill="#f4efe4"/><circle cx="520" cy="62" r="24" fill="#f2c879"/></svg>
`;
const TIDES = '# Tides\n\nLow at six.\n';
const HANDBOOK = '# Handbook\n\nWho takes a boat out writes it in the book. Back to [the beginning](../README.md).\n';
const SCRIPT = `// Fills the harbor with made-up bookings.
import { writeFile } from 'node:fs/promises';

const NAMES = ['Sam', 'Dana', 'Lee', 'Kim'];

/** @param {number} many */
export async function fill(many) {
  const bookings = Array.from({ length: many }, (_, i) => ({ id: i + 1, who: NAMES[i % NAMES.length], seats: 1 + (i % 4) }));
  await writeFile('bookings.json', \`\${JSON.stringify(bookings, null, 2)}\\n\`);
}

await fill(Number(process.argv[2] ?? 20));
`;
const CARGO = '[package]\nname = "harbor"\nversion = "0.3.0"\nedition = "2024"\n\n[dependencies]\n';

export const MADE: readonly Made[] = [
  { id: 'first', who: 'Lee', ago: 41 * DAY, title: 'Begin with an empty harbor', files: { 'README.md': '# code\n\nBooks boats. `cargo run` starts it.\n', 'src/main.rs': FIRST_MAIN, 'src/harbor/mod.rs': FIRST_HARBOR, 'Cargo.toml': CARGO.replace('0.3.0', '0.1.0') } },
  { id: 'tides', after: ['first'], who: 'Dana', ago: 33 * DAY, title: 'Write down the tides', files: { 'docs/tide table, 2027 & later.md': TIDES, 'docs/handbook.md': HANDBOOK } },
  { id: 'boats', after: ['tides'], who: 'Lee', ago: 20 * DAY, title: 'Put three boats in the harbor', body: 'Gannet and Tern can always go out. Old Mary needs 140 centimeters.\n\nThe list is in the code until there is a place to store it.', files: { 'src/harbor/mod.rs': HARBOR, 'src/tide.rs': TIDE } },
  { id: 'script', after: ['boats'], who: 'Claude', ago: 9 * DAY, title: 'Add a script that makes bookings up', files: { 'tools/fill.js': SCRIPT } },
  { id: 'port', after: ['script'], who: 'Sam', ago: 3 * DAY + 2 * HOUR, title: 'Say which port to use', files: { 'src/main.rs': MAIN, 'Cargo.toml': CARGO } },
  { id: 'readme', after: ['port'], who: 'Dana', ago: 3 * DAY, title: 'Explain how to start it, with a picture', files: { 'README.md': README, 'docs/harbor.svg': PICTURE } },
  { id: 'cosine', after: ['port'], who: 'Lee', ago: 26 * HOUR, title: 'Let the water rise and fall', files: { 'src/tide.rs': BETTER_TIDE } },
  { id: 'steady', after: ['cosine'], who: 'Lee', ago: 2 * HOUR, title: 'Test the tide at noon', files: { 'tests/tide.rs': '#[test]\nfn there_is_water_at_noon() {\n    assert!(harbor::tide::now() > 0);\n}\n' } },
  { id: 'old', after: ['tides'], who: 'Dana', ago: 30 * DAY, title: 'Try it with paper', files: { 'docs/handbook.md': `${HANDBOOK}\nWe could also use paper.\n` } },
  // Changes what `main` changed too, and a file that is gone there.
  {
    id: 'signs', after: ['script'], who: 'Claude', ago: 3 * DAY + HOUR, title: 'Say who is on the pier', body: '',
    files: { 'src/main.rs': FIRST_MAIN.replace('boats are free', 'boats are free, ask Jo'), 'README.md': '# code\n\nBooks boats. Jo is on the pier from nine.\n', 'Cargo.toml': CARGO.replace('0.3.0', '0.2.0') },
  },
];

export const BRANCHES: Readonly<Record<string, string>> = { main: 'readme', 'tide/real-water': 'steady', paper: 'old', signs: 'signs' };
export const TAGS: Readonly<Record<string, { on: string; message: string | null }>> = { 'v0.3.0': { on: 'readme', message: 'Boats, tides and a picture' }, 'v0.1.0': { on: 'first', message: null } };

export const PULLS: readonly { id: string; number: number; title: string; text?: string; author: string; from: string; into: string; head: string; base?: string; state: 'open' | 'merged' | 'closed'; draft?: boolean; reviewers?: string[]; labels?: string[]; ago: number; ended?: number; by?: string }[] = [
  { id: 'water', number: 3, title: 'Let the water rise and fall', text: 'Until now it was always 90 centimeters deep, so Old Mary never went out.\n\n- The depth follows a cosine, from one high water to the next\n- There is a test for noon', author: 'lee', from: 'tide/real-water', into: 'main', head: 'steady', state: 'open', reviewers: ['sam', 'dana'], ago: 2 * HOUR },
  { id: 'paper', number: 2, title: 'Try it with paper', author: 'dana', from: 'paper', into: 'main', head: 'old', state: 'open', draft: true, ago: 30 * DAY },
  { id: 'signs', number: 4, title: 'Say who is on the pier', text: 'So nobody has to look for Jo.', author: 'claude', from: 'signs', into: 'main', head: 'signs', state: 'open', ago: 2 * DAY },
  { id: 'port', number: 1, title: 'Say which port to use', author: 'sam', from: 'port', into: 'main', head: 'port', base: 'script', state: 'merged', ago: 4 * DAY, ended: 3 * DAY, by: 'dana' },
];
export const REVIEWS: readonly { id: string; pull: string; who: string; says: 'approved' | 'changes' | 'comment'; text?: string; ago: number }[] = [
  { id: 'r1', pull: 'water', who: 'dana', says: 'approved', text: 'I checked it against the table on the wall.', ago: HOUR },
];
export const CHECKS: readonly { id: string; pull: string; name: string; state: 'passed' | 'failed' | 'running'; text?: string; ago: number }[] = [
  { id: 'c1', pull: 'water', name: 'tests', state: 'passed', text: '14 tests in 3 seconds', ago: HOUR },
  { id: 'c2', pull: 'paper', name: 'tests', state: 'failed', text: 'There is no paper in the harbor', ago: 29 * DAY },
];
export const RUNS: readonly { id: string; number: number; title: string; name: string; event: string; branch: string; on: string; state: 'passed' | 'failed' | 'running'; ago: number }[] = [
  { id: 'r3', number: 3, title: 'Read the real water', name: 'Tests', event: 'pull_request', branch: 'tide/real-water', on: 'water', state: 'running', ago: 2 * MINUTE },
  { id: 'r2', number: 2, title: 'Print the tides on paper', name: 'Tests', event: 'push', branch: 'paper', on: 'paper', state: 'failed', ago: 29 * DAY },
  { id: 'r1', number: 1, title: 'Boats of up to twelve meters', name: 'Deploy to the harbor', event: 'workflow_dispatch', branch: 'main', on: 'port', state: 'passed', ago: 30 * DAY },
];
export const WORKFLOWS = [
  { path: '.github/workflows/tests.yml', name: 'Tests', on: ['push', 'pull_request'], by_hand: false, inputs: [], jobs: ['tests'], uses: ['actions/checkout@v4'], notes: [] },
  { path: '.github/workflows/deploy.yml', name: 'Deploy to the harbor', on: ['workflow_dispatch'], by_hand: true, inputs: [{ name: 'where', about: 'Where to', kind: 'choice', required: true, default: 'jetty', options: ['jetty', 'harbor'] }], jobs: ['deploy'], uses: [], notes: [{ line: 9, job: 'deploy', stops: false, text: 'there are no tokens here for signing in at a cloud (`id-token`)' }] },
];
export const THREADS: readonly { id: string; pull: string; path: string; line: number; remarks: readonly { who: string; ago: number; text: string }[] }[] = [
  { id: 'between', pull: 'water', path: 'src/tide.rs', line: 5, remarks: [{ who: 'dana', ago: HOUR, text: 'Where does this number come from?' }, { who: 'lee', ago: 50 * MINUTE, text: 'Half a lunar day, in seconds.' }] },
];

export const RELEASES: readonly { id: string; tag: string; title: string; text?: string; on: string; author: string; ago: number; files: readonly string[] }[] = [
  { id: 'v3', tag: 'v0.3.0', title: 'Boats, tides and a picture', text: 'The first one that people can use.\n\n- Three boats\n- The port can be chosen', on: 'readme', author: 'dana', ago: 3 * DAY, files: ['harbor-linux.tar.gz', 'harbor-mac.zip'] },
];
export const RULES: readonly { id: string; branches: string; keep_history?: boolean; keep?: boolean; through_pull?: boolean; approvals?: number; checks?: readonly string[] }[] = [
  { id: 'releases', branches: 'release/*', keep_history: true, keep: true, through_pull: true, approvals: 1, checks: ['tests'] },
];
/** Of Sam. */
export const UNFINISHED: readonly { device: string; branch: string; ago: number; files: readonly string[]; total: number }[] = [
  { device: 'laptop', branch: 'tide/real-water', ago: 10 * MINUTE, files: ['src/tide.rs', 'tests/tide.rs', 'docs/tides.md'], total: 3 },
];
