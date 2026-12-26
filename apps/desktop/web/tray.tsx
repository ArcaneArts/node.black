// The window of the tray: what is going on, what needs somebody, and pause. Everything it says
// comes from `apps/desktop/src`, so the icon, a notice and this window never disagree.

import { Act, ActMenu, ActRow, type Acts, acts, Ago, List, Screen, Section, size, Strong, Switch, SyncMark, Text, useWords } from '@node-black/ui';
import { AppWindow, ArrowDown, ArrowUp, CloudOff, Folder as FolderIcon, FolderOpen, FolderPlus, LogIn, Pause as PauseIcon, Play, Power, Unlink } from 'lucide-react';
import { useEffect, useState } from 'react';
import type { Folder, Settings, Tray, Wire } from './wire.ts';

const mac = navigator.userAgent.includes('Mac');

/** What passing files directly means at this moment. Nobody should wonder about an open port. */
function passing({ on, off_for_all, listens }: Settings['near']): { note: string; not?: string } {
  if (off_for_all) return { note: '', not: 'An Admin turned this off for everybody. All files come from the server.' };
  if (!on) return { note: 'All files come from the server.' };
  const here = mac ? 'this Mac' : 'this computer';
  return {
    note: listens.length > 0
      ? `Another computer is in your network. Large files go straight between it and ${here}, which listens at ${listens.join(' and ')}. The server decides who gets what.`
      : `Large files go straight between ${here} and others in your private network. No other is there right now, so nothing is open.`,
  };
}

export function TrayWindow({ wire, first, start }: { wire: Wire; first: Tray; start: Settings }) {
  const [tray, setTray] = useState(first);
  const [settings, setSettings] = useState(start);
  useEffect(() => wire.hear(setTray), [wire]);
  const again = async () => setSettings(await wire.settings());
  useEffect(() => wire.hearSettings(() => void again()), [wire]);

  const { clock, heading } = useWords();
  const resumes = tray.resumes === null ? null : `Goes on ${heading(tray.resumes) === 'Today' ? 'at' : `${heading(tray.resumes).toLowerCase()} at`} ${clock(tray.resumes)}`;

  const pause = acts<Tray>()('pause', {
    hour: { label: 'For an hour', does: () => wire.pause('hour') },
    morning: { label: 'Until tomorrow', does: () => wire.pause('morning') },
    open: { label: 'Until I go on', does: () => wire.pause('open') },
  });
  const all = acts<Tray>()('tray', {
    open: { label: 'Open node.black', icon: AppWindow, does: () => wire.openApp() },
    bring: { label: 'Sync a folder', icon: FolderPlus, fits: () => tray.glance !== 'signed_out', does: () => wire.bring() },
    folder: { label: 'Show my folders', icon: FolderOpen, fits: () => tray.folders.length > 0, does: () => wire.openFolder() },
    starts: { label: 'Start with this computer', icon: Power, on: () => settings.starts, does: async () => { await wire.starts(!settings.starts); await again(); } },
    quit: { label: 'Quit', does: () => wire.quit() },
  });
  const folder = acts<{ synced: Folder }>()('folder', {
    show: { label: 'Show the files', icon: FolderOpen, fits: ({ synced: on }) => !on.gone, does: ({ synced: on }) => wire.does({ do: 'show', path: on.path }) },
    open: { label: 'Open in node.black', icon: AppWindow, does: ({ synced: on }) => wire.does({ do: 'open', node: on.node }) },
    stop: { label: 'Stop syncing', icon: Unlink, fits: ({ synced: on }) => !on.made, does: ({ synced: on }) => wire.does({ do: 'let_go', folder: on.id }) },
    away: { label: mac ? 'Remove from this Mac' : 'Remove from this computer', icon: CloudOff, fits: ({ synced: on }) => on.made && !on.gone, does: ({ synced: on }) => wire.does({ do: 'put_away', folder: on.id }) },
    back: { label: 'Bring it back', icon: ArrowDown, fits: ({ synced: on }) => on.gone, does: ({ synced: on }) => wire.does({ do: 'let_go', folder: on.id }) },
  });
  const trayActs: Acts<Tray> = [all.open, all.bring, all.folder, '-', all.starts, '-', all.quit];
  const folderActs: Acts<{ synced: Folder }> = [folder.show, folder.open, '-', folder.stop, folder.away, folder.back];

  if (tray.glance === 'signed_out') {
    return (
      <Screen title={tray.title} acts={trayActs} on={tray} room="reading">
        <Text quiet>{tray.note}</Text>
        <Section>
          <ActRow><Act main do={{ label: 'Sign in', icon: LogIn, does: () => wire.does({ do: 'sign_in' }) }} /></ActRow>
        </Section>
      </Screen>
    );
  }

  const empty = tray.folders.length + tray.lately.length + tray.moving.length + tray.needs.length === 0;
  return (
    <Screen
      title={tray.title}
      acts={trayActs}
      on={tray}
      room="reading"
      tools={tray.paused ? undefined : <ActMenu about="Pause" icon={PauseIcon} acts={[pause.hour, pause.morning, pause.open]} on={tray} />}
    >
      {(tray.note || resumes) && <Text quiet>{[resumes, tray.note].filter(Boolean).join('. ')}</Text>}
      {tray.paused && (
        <Section>
          <ActRow><Act main do={{ label: 'Go on', icon: Play, does: () => wire.pause(null) }} /></ActRow>
        </Section>
      )}
      {empty && (
        <Section title="Nothing is kept here yet" act={<Act do={all.bring} on={tray} plain />}>
          <Text quiet>Choose <Strong>Always sync</Strong> on anything in node.black, or sync a folder you have.</Text>
        </Section>
      )}
      {tray.needs.map((need) => (
        <Section key={need.id} title={need.name}>
          <Text quiet>{need.why}</Text>
          <ActRow>
            {need.does.map((one) => <Act key={one.label} do={{ label: one.label, does: () => wire.does(one.does) }} />)}
          </ActRow>
        </Section>
      ))}
      {tray.moving.length > 0 && (
        <Section title="On its way" quiet>
          <List
            label="On its way"
            rows={tray.moving.map((one) => ({
              id: one.id,
              name: one.name,
              picture: <SyncMark sync="here" progress={one.progress} />,
              note: `${size(one.bytes * one.progress)} of ${size(one.bytes)}`,
              end: one.up ? <ArrowUp size={14} aria-label="Going up" /> : <ArrowDown size={14} aria-label="Coming down" />,
            }))}
          />
          {tray.more > 0 && <Text quiet small>And {tray.more.toLocaleString('en')} more</Text>}
        </Section>
      )}
      {tray.lately.length > 0 && (
        <Section title="Lately" quiet>
          <List
            label="Lately"
            few={3}
            rows={tray.lately.map((one, i) => ({ id: `${one.at}-${i}`, name: one.name, note: one.did, end: <Ago at={one.at} />, node: one.node }))}
            onOpen={(one) => wire.does({ do: 'open', node: one.node })}
          />
        </Section>
      )}
      {tray.folders.length > 0 && (
        <Section title="Folders" quiet>
          <List
            label="Folders"
            few={5}
            // A list strikes through what is in the trash, and this is only not here.
            rows={tray.folders.map(({ gone: _, ...one }, at) => ({ ...one, id: String(one.id), synced: tray.folders[at]!, icon: FolderIcon, note: one.says ?? one.place }))}
            acts={folderActs}
            onOpen={folder.show.does}
          />
        </Section>
      )}
      <Section title="In the same network" quiet>
        <Switch name="Pass files directly" on={settings.near.on && !settings.near.off_for_all} onSwitch={(on) => void wire.direct(on).then(again)} {...passing(settings.near)} />
      </Section>
    </Screen>
  );
}
