// What a driver brings to the screen. Its folder has `web/index.ts`, which
// exports one of these as its default. The main app loads all of them, and an
// app for one job loads the ones it needs.

import type { Entry, Notice, Part, Status } from '@node-black/client';
import type { Acts, Icon, Lead, Live } from '@node-black/ui';
import type { ComponentType } from 'react';

/** Loaded when it is needed, so an app starts fast:
 * `screen: () => import('./screen.tsx')`. The file exports it as its default. */
export type Lazy<P> = () => Promise<{ default: ComponentType<P> }>;

/** Where a browser can load a node from: as it was at a revision, or something
 * its driver lists below it, such as the `small.jpg` of a photo. */
export type AddressOf = (options?: { rev?: number; below?: string }) => string;

/** How one kind of node looks and opens. The words for it, such as its name and
 * its actions, come from the driver's manifest and are not repeated here. */
export interface KindWeb {
  icon: Icon;
  /** For a kind whose nodes do not all have the same one, such as files. */
  iconOf?: (node: Entry) => Icon;
  /** What stands in front of its name instead of an icon, such as a small
   * picture or a face. */
  lead?: (node: Entry, address: AddressOf) => Lead | undefined;
  /** What each of these is called for whoever looks, if that is not its name: a
   * conversation has the names of the others in it. It is a hook, for the places in
   * the sidebar. `null` for one that is not known yet. */
  useNames?: (refs: readonly string[]) => ReadonlyMap<string, (Lead & { name: string }) | null>;
  /** Its page. Without one it opens as a folder if other nodes can be in it,
   * and otherwise says that there is no preview. Start from `NodeScreen`. */
  screen?: Lazy<KindScreen>;
  /** A look at it, beside a list. Fill a `Look` from `@node-black/ui`. */
  look?: Lazy<{ node: Entry }>;
  /** Itself in the middle of a text, alive, such as the coming days of a
   * calendar: `![Harbor](node:k29x)` in a note. Start from `Embed` in
   * `@node-black/ui`. Without it there is a card with its name and what is going
   * on. Whoever reads the text sees only what they may see: the app asks for the
   * node first, and draws nothing of yours for somebody without access. */
  embed?: Lazy<KindEmbed>;
  /** What Space shows of one in a list, large and to look at. Put it in a `QuickPage`
   * from `@node-black/ui`, which also takes controls for the bar. It is gone through
   * quickly, so stop what plays, and save, when it goes. Looking changes nothing: mark
   * nothing as read. `useLooked` counts it as opened, where it shows the same as the
   * page. Without it, people see the `embed`, or else the `look`. */
  quick?: Lazy<KindQuick>;
  /** What somebody sees who only has a link to one, or to a folder with one in it.
   * They have no account, and your driver is never asked anything: there is the
   * node, and with `read` its contents. Leave out what is about people. Without
   * it, the page says that it cannot be shown through a link. */
  opened?: KindOpened;
  /** People who cannot open one still see what it is and can open its page,
   * such as an avatar. The page gets a node whose `level` is null. */
  open?: true;
  /** A large picture, for a folder that is shown as pictures. */
  cover?: (node: Entry, address: AddressOf) => string | undefined;
  /** Whether a name on the way to something it lists is only a word of its driver,
   * such as the `inside` of an archive. The path on the screen leaves it out. */
  unsaid?: (names: readonly string[], at: number) => boolean;
  /** What is going on with it, in a few words, for its row: `4 unread`. It is
   * made from the numbers and the health the driver reports. Without this, a
   * node that is stuck still says why. */
  now?: (status: Status, node: Entry) => Live | undefined;
  /** Where an Admin puts it right when it is stuck, such as with a new password.
   * It stands beside the reason. */
  fix?: { label: string; does: (node: Entry) => void };
  /** More for its menu. The actions every node has are there already. */
  acts?: Acts<Entry>;
  /** Which of the actions in the manifest are in its menu, by their IDs. Left
   * out, all of them. Give this where the screen does most of it by itself, or
   * where some of them only answer a question. */
  menu?: readonly string[];
  /** What "Add" says for a new one, if people make them by hand. With `does`
   * it asks for more than a name first, and `in: 'users'` is only offered in the
   * folder of all people. */
  adds?: { label: string; icon?: Icon; name: string } | { label: string; icon?: Icon; does: (folder: Entry) => void; in?: 'users' } | undefined;
}

/** What a quick look gets. Around it are its name and what can be done with it. */
export interface KindQuick {
  /** Or something your driver lists in one, such as a file in an archive. */
  node: Entry;
}

/** A kind on the page behind a link for anybody. */
export interface KindOpened {
  screen: Lazy<{ node: Entry }>;
  /** How much room it needs, as on a `Screen`. */
  room?: (node: Entry) => 'normal' | 'reading' | 'full';
  /** False if there is nothing to download. */
  saves?: false;
  /** What whoever has the link can do, for the person who makes one. Left out, it is
   * looking and downloading. */
  says?: string;
}

export interface KindScreen {
  node: Entry;
  /** Which part of it somebody came for: the path of something its driver
   * lists, or a record. Going from one part to the next keeps the screen, and
   * asks nobody. `useAddress()(node, { at })` is where a part opens. */
  at: Part;
}

/** What stands after the node in the address of an embed. */
export interface KindEmbed {
  node: Entry;
  /** Something its driver lists, such as `src/holds.rs` in a repository. Whether
   * it is there, your screen has to ask. */
  path: string | undefined;
  /** Which part of it, or which one: `{ type: 'view', id: 'board' }` for
   * `node:k29x#view/board`. People write these by hand too, so it may be
   * anything. Show the whole thing if it makes no sense. */
  part: { type: string; id: string } | undefined;
}

/** An app: every node of one kind or shape, wherever it lives, side by side.
 * It owns nothing. */
export interface AppWeb {
  /** Also its address: `/apps/calendar`. */
  id: string;
  name: string;
  icon: Icon;
  /** What it finds. A node of this kind without a page of its own opens in the
   * app, and so does every link to one inside the app. */
  finds: { kind: string } | { shape: string };
  /** The whole app. */
  screen: Lazy<AppScreen>;
  /** Its list has a field for searching at the top. Then an app that is only this
   * one has no other button for it, and the list says how to look everywhere:
   * `useEverywhere`. */
  seeks?: true;
  /** Somebody shared something from another app of their phone. It is kept, and
   * then the app opens at `?new`, where it asks where that goes. Left out where
   * an app has no use for it. */
  takes?: (it: { text: string; files: readonly File[] }) => void;
  /** How many are waiting, for the number beside its name. It is made from the
   * status of everything the app finds. */
  count?: (all: readonly { node: Entry; status: Status }[]) => { count: number; loud?: boolean };
  /** What it opens up below its name in the sidebar of a computer, for as long as
   * somebody is in the app. Left out, it does not. */
  beside?: AppBeside;
}

/** The single ones below an app in the sidebar. Pressing one opens the app at
 * `?open=` with its ref, and pressing the app shows all of them together again.
 * With less than two there is nothing to choose, and nothing opens up. */
export interface AppBeside {
  /** `all` for everything the app finds. `lately` for those this person was at
   * lately, the latest first, where people have too many to list them. */
  which: 'all' | 'lately';
  /** How they look here and in which order, if that is not their icon and their name.
   * Leave out what should not be there. It is a hook. Take what your app has already
   * and ask for nothing: it runs while the app is closed as well, with none. */
  useThese?: (nodes: readonly Entry[]) => readonly These[];
  /** What of the address stays when somebody goes from one to the next, such as the
   * week they look at. Left out, nothing. */
  stays?: (at: string) => string;
  /** Which one somebody is at, if that is not simply the one in `open`. */
  at?: (screen: AppScreen) => string | undefined;
}
/** One of them. */
export interface These extends Lead {
  ref: string;
  name: string;
}

export interface AppScreen {
  /** The rest of the address: `week/2026-12-21`. Change it with `go` and
   * `replace`, so Back works and a link leads to the same place. */
  at: string;
  /** The ref somebody came for, such as a calendar they opened in the tree, or
   * one event in it. */
  open: string | undefined;
}

/** A file, with the text of the version that is open. A letter has none here: it
 * can be too long, and the files driver takes it apart below the file. */
export interface FileBody {
  node: Entry;
  text: string;
}

/** What came with a notice, such as an invitation. Whoever got it may read it,
 * also if they cannot open what it is about. */
export interface NoticeBody {
  notice: Notice;
  text: string;
  onClose: () => void;
}

/** Something else that can be made of some files, with a page of its own: what
 * becomes of an export from another service. It has the address of the file and
 * `?bring`, if that is its `id`, so Back works and a link leads there. */
export interface FileOffer {
  id: string;
  /** For the menu of the file. */
  label: string;
  icon: Icon;
  /** Which files, by name. Say too often yes than too seldom: `strip` can look
   * into the file. */
  fits: (name: string) => boolean;
  /** At the top of the page of the file. It draws a `Strip`, or nothing if the
   * file turns out to be something else. */
  strip: Lazy<{ node: Entry }>;
  /** Start it from `NodeScreen`. */
  page: Lazy<{ node: Entry }>;
}

export interface DriverWeb {
  /** The ID from the manifest. */
  id: string;
  /** By the ID of the kind. */
  kinds: Readonly<Record<string, KindWeb>>;
  apps?: readonly AppWeb[];
  /** What it draws on the page of a file that is really one of its own, by
   * ending: `{ 'ics ical ifb': () => import('./src/file.tsx') }`. The page keeps
   * its versions and comments. People rename files, so say it kindly if the
   * text turns out to be something else. */
  files?: Readonly<Record<string, Lazy<FileBody>>>;
  /** What else can be made of a file. */
  offers?: readonly FileOffer[];
  /** What it draws when somebody opens a notice that came with one of its
   * files. `fits` looks at the text. */
  brought?: { fits: (text: string) => boolean; body: Lazy<NoticeBody> };
  /** Pages with nothing around them, by their address: `connect` for `/connect`.
   * For something to decide, where a way to other places would be in the way.
   * They begin with `Front`. */
  pages?: Readonly<Record<string, Lazy<object>>>;
}

/** `export default driver({ id: 'calendar', … })` */
export const driver = (web: DriverWeb): DriverWeb => web;
