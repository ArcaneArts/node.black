// Builds one app for one platform:
//
//   node apps/shell/app.ts main desktop
//   node apps/shell/app.ts main iphone            for the simulator, needs no account
//   node apps/shell/app.ts main iphone --device   for a real phone, unsigned
//   node apps/shell/app.ts main android
//
// Add --release for a small and fast build. The last line it prints is the file it made.

import { spawnSync } from 'node:child_process';
import { chmodSync, mkdirSync, readFileSync, readdirSync, statSync, writeFileSync } from 'node:fs';
import { homedir } from 'node:os';
import { delimiter, join } from 'node:path';

const shell = import.meta.dirname;
const [name = '', platform = '', ...flags] = process.argv.slice(2);
const release = flags.includes('--release');
const device = flags.includes('--device');
const profile = release ? 'release' : 'debug';

const app = join(shell, '..', name);
const config = JSON.parse(readFileSync(join(app, 'tauri.conf.json'), 'utf8')) as { productName: string; build: { frontendDist: string } };
const target = process.env['CARGO_TARGET_DIR'] ?? join(shell, '..', 'target');
const env: NodeJS.ProcessEnv = { ...process.env, CARGO_TARGET_DIR: target };

function run(command: string, args: string[], cwd = app) {
  const windows = process.platform === 'win32';
  const done = spawnSync(command, args, { cwd, env, stdio: ['inherit', 2, 2], shell: windows });
  if (done.error) throw done.error;
  if (done.status !== 0) process.exit(done.status ?? 1);
}

const cli = join(shell, 'node_modules', '@tauri-apps', 'cli', 'tauri.js');
const tauri = (...args: string[]) => run('node', [cli, ...args]);
const shared = ['--ci', '--config', join('..', 'shell', 'shell.json')];

// Every size of the icon, made from one picture. A new phone project starts with Tauri's logo, and
// this replaces it, so it comes after `init`.
const icons = () => tauri('icon', 'icon.svg');

/** The window of the tray, beside the page of the app. */
function trayWindow() {
  const from = join(shell, '..', 'desktop');
  const to = join(app, config.build.frontendDist, 'tray');
  run('node', [join(from, 'node_modules', 'vite', 'bin', 'vite.js'), 'build', '--logLevel', 'warn', '--outDir', to, '--emptyOutDir'], from);
}

function desktop(): string {
  trayWindow();
  icons();
  tauri('build', ...shared, ...(release ? [] : ['--debug']), ...flags.filter((f) => f !== '--release'));
  return join(target, profile, 'bundle');
}

// Tauri installs these two with Homebrew when they are missing, and upgrades other things on the way.
// Neither is used here, so the last place in PATH says they exist. Real ones still come first.
function pretend() {
  const folder = join(target, 'pretend');
  mkdirSync(folder, { recursive: true });
  for (const tool of ['idevicesyslog', 'pod']) {
    writeFileSync(join(folder, tool), '#!/bin/sh\nexit 0\n');
    chmodSync(join(folder, tool), 0o755);
  }
  env['PATH'] = [env['PATH'], folder].join(delimiter);
}

function iphone(): string {
  pretend();
  tauri('ios', 'init', '--skip-targets-install', ...shared);
  icons();
  const project = `nbk-${name}`;
  const out = join(target, 'xcode', name);
  run('xcodebuild', [
    '-project', join('gen', 'apple', `${project}.xcodeproj`),
    '-scheme', `${project}_iOS`,
    '-configuration', profile,
    '-destination', device ? 'generic/platform=iOS' : 'generic/platform=iOS Simulator',
    '-derivedDataPath', out,
    '-quiet',
    // A simulator takes a signature from nobody, and needs one for anything shared between apps.
    device ? 'CODE_SIGNING_ALLOWED=NO' : 'CODE_SIGN_IDENTITY=-',
    'build',
  ]);
  return join(out, 'Build', 'Products', `${profile}-${device ? 'iphoneos' : 'iphonesimulator'}`, `${config.productName}.app`);
}

function android(): string {
  env['ANDROID_HOME'] ??= join(homedir(), 'Library', 'Android', 'sdk');
  env['NDK_HOME'] ??= newest(join(env['ANDROID_HOME'], 'ndk'));
  tauri('android', 'init', '--skip-targets-install', ...shared);
  callTauri(join(app, 'gen', 'android', 'buildSrc'));
  icons();
  tauri('android', 'build', '--apk', '--target', 'aarch64', ...shared, ...(release ? [] : ['--debug']));
  return newestFile(join(app, 'gen', 'android', 'app', 'build', 'outputs', 'apk'), '.apk');
}

// Gradle calls Tauri back to build the Rust half. What Tauri writes there only works when a package
// manager started it, so this puts in the path of the tool itself.
function callTauri(folder: string) {
  const file = newestFile(folder, 'BuildTask.kt');
  const before = readFileSync(file, 'utf8');
  const after = before.replace('listOf("tauri", ', () => `listOf(${JSON.stringify(cli)}, `);
  if (after === before) throw new Error(`Tauri changed ${file}, so app.ts has to change with it`);
  writeFileSync(file, after);
}

const newest = (folder: string) =>
  join(folder, readdirSync(folder).sort((a, b) => a.localeCompare(b, 'en', { numeric: true })).at(-1) ?? '');

function newestFile(folder: string, end: string): string {
  const files = readdirSync(folder, { recursive: true, encoding: 'utf8' }).filter((f) => f.endsWith(end)).map((f) => join(folder, f));
  const [first] = files.sort((a, b) => statSync(b).mtimeMs - statSync(a).mtimeMs);
  if (!first) throw new Error(`Nothing ending in ${end} was made in ${folder}`);
  return first;
}

const build = { desktop, iphone, android }[platform];
if (!build) {
  console.error('Usage: node apps/shell/app.ts <app> <desktop | iphone | android> [--device] [--release]');
  process.exit(2);
}
console.log(build());
