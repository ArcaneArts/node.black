// Made from the list of operations in nbk-core by tools/generate.ts. Do not
// change it by hand.

/** Access that comes from a folder above. */
export type Above = {
  /** The folder. Null if you cannot open it. */
  from: Crumb | null;
  /** What was given there. */
  share: Share;
};

/** Who can open a node, and why. */
export type Access = {
  /** Who asked for access. Only told to Admins. */
  asked: Asked[];
  /** Who would come in from above if it was not limited. */
  kept_out: Has[];
  /** Whether only Admins come in from above. */
  limited: boolean;
  /** Links that show this to anybody who has them. Only told to Admins. */
  links: OpenLink[];
  /** The node. */
  ref: Ref;
  /** Its revision. */
  rev: number;
  /** Everybody who has access, highest level first. */
  users: Has[];
};

/** Something that can be done to a node. Start from `ActionDef::new`. */
export type ActionDef = {
  /**
   * The one type of record that an action for `anyone`
   * may add. It cannot change or remove anything.
   *
   * For an action by link, somebody without an account may
   * also change one. The core does not know which of them are theirs. The driver
   * has to, such as from a secret it gave them.
   */
  adds: string | null;
  /**
   * Whether people here who cannot open the node may use it too, once an
   * Admin of the node has switched that on. It may only reply, such as with
   * when somebody is free. A form that adds something is the exception, see
   * `adds`.
   */
  anyone: boolean;
  /** Whether it works on something the driver lists, given by its path. */
  below: boolean;
  /**
   * Whether somebody without an account may use it, who has a link that leads
   * straight to this node, such as to fill in a form. The caller is a
   * stranger then. It takes no user, node or
   * secret from them, and it may only reply, or do what
   * `adds` says. Nothing it replies may be news to anybody
   * who has the link.
   */
  by_link?: boolean | undefined;
  /** Whether it may wait until a device is online again. */
  can_wait: boolean;
  /** Unique inside the kind, such as `move`. */
  id: string;
  /** What it asks for. */
  input: FieldDef[];
  /**
   * Whether it looks around in other nodes as whoever uses it, with
   * `Cx::look`. Then it may only reply. What somebody can
   * open must not end up in a node that others can open.
   */
  looks_around?: boolean | undefined;
  /** The words on the button. */
  name: string;
  /**
   * The lowest level that may use it. An action that needs Read may only
   * change records that are `personal` or
   * `of` whoever uses it.
   */
  needs: Level;
  /** The type of record it works on, or `None` for the node itself. */
  on: string | null;
  /**
   * Whether whoever uses it may let the node act for them from then on, see
   * `Outcome::stand`. People are told first.
   */
  stands?: boolean | undefined;
  /** Whether it can be taken back. */
  undo: Undo;
};

/** One kind of line in the activity list. */
export type ActivityDef = {
  /** Unique inside the kind, such as `moved`. */
  id: string;
  /**
   * The line, after the person's name: `moved {title} to {start}`. Stored as
   * data so old lines still read well if the driver is gone.
   */
  text: string;
};

/** Who may have something at this moment. */
export type Allowed = {
  /** When the server looked, in milliseconds since it was started. */
  at: number;
  /**
   * For each that was asked about, what to give, or nothing. Nobody says why
   * not.
   */
  permits: (StoredBlob | null)[];
  /** Another one after every start of the server. `at` counts from there. */
  run: string;
};

/** Someone who would like access. */
export type Asked = {
  /** When they last tried. */
  at: number;
  /** The level that would be enough. */
  level: Level;
  /** What they wrote, if they did. */
  message: string;
  /** How often. */
  times: number;
  /** Who. */
  user: UserName;
};

/**
 * Something in a folder on another server, and how that and the tree are in
 * line.
 */
export type Away = {
  /**
   * When somebody last looked at what is in this folder over there. Null for
   * a file, and for a folder nobody has looked into.
   */
  looked: number | null;
  /**
   * For a file that nobody has read since it was found over there: a mark in
   * place of `hash`. With other contents it is another one.
   */
  mark: string | null;
  /**
   * Whether a file as it is now would be gone for good if somebody replaced it.
   * It is larger than what is kept of this folder. For the same reason it
   * cannot go to the trash, and only an Admin can delete it.
   */
  no_way_back: boolean;
  /** What is in the way of that, or of looking there, if something is. */
  trouble: string | null;
  /** Whether something about it was changed here that is not over there yet. */
  waiting: boolean;
};

/** Decides what deleting a node means. */
export type Backing = "owned" | "reference";

/** Something that points at a node. */
export type Backlink = {
  /** The node it is in, or is. */
  entry: Entry;
  /** The exact place, such as one record. */
  ref: Ref;
};

/** One part of a long list. */
export type BacklinkPage = {
  /** What is on this page. */
  items: Backlink[];
  /** Send this as `after` to get the next page. Null at the end. */
  next: string | null;
};

/** A place that backups go to. */
export type BackupPlace = {
  /** How many minutes there are between two backups. */
  every: number;
  /** Set if it does not work. */
  failing: Failing | null;
  /** The folder there, or the bucket. For a folder here it is the same as `path`. */
  folder: string;
  /** Everything until then is safe. Null if there is no backup yet. */
  good: number | null;
  /**
   * Whether nothing can be removed there, because whoever signs in may not. Then
   * old moments stay, and it only grows.
   */
  keeps_all: boolean;
  /**
   * The folder on the computer that runs the server, or an address such as
   * `sftp://sam@nas.home/srv/backup`. The same one works with `nbk restore`.
   */
  path: string;
  /** The region of a bucket. */
  region: string | null;
  /**
   * Whether it is on the same disk as the organization, so that one broken disk
   * takes both.
   */
  same_disk: boolean;
  /** The server, if it is another one. */
  server: string | null;
  /** The key that an SFTP server showed the first time. */
  server_key: string | null;
  /** How many moments the organization can be brought back to. */
  states: number;
  /**
   * The access key of a bucket, or the name to sign in with. The password is
   * never shown.
   */
  user: string | null;
  /** What kind of place it is. */
  way: BackupWay;
};

/** How the backups of an organization are doing. */
export type Backups = {
  /** Whether files from before they were encrypted are still being encrypted. */
  encrypting: boolean;
  /**
   * Whether that is on another disk than everything else. If it is not,
   * whoever has the disk has both.
   */
  key_apart: boolean;
  /**
   * The file with the key, on the computer that runs the server. The key
   * itself is only shown there, with `nbk key`.
   */
  key_at: string;
  /**
   * Whether somebody said that the key is written down somewhere else.
   * Without it nobody can read the files or open a backup.
   */
  key_saved: boolean;
  /** Where backups go. */
  places: BackupPlace[];
  /**
   * What is damaged in the organization itself, in words. The backups keep it
   * as it was before.
   */
  troubles: string[];
};

/** What kind of place backups go to. */
export type BackupWay = "folder" | "s3" | "sftp";

/**
 * How people call each other at a node. Whoever can open it sees who is in a
 * call there, and can join.
 */
export type CallDef = {
  /** The lowest level that may start one. */
  needs: Level;
  /**
   * The runner that runs once when a call is over, as nobody. In place of its
   * memo it gets a `CallOver` to read, and nobody else can
   * give it one. It is one that runs when `Asked`.
   */
  over: string;
  /**
   * Whether it rings for everybody who can open the node, as between a few
   * people. Without it they only see that there is one.
   */
  rings: boolean;
};

/** What an action did. */
export type Called = {
  /**
   * The number of the change, for taking it back. Null if nothing
   * changed.
   */
  change: number | null;
  /** The driver's answer. */
  reply: unknown;
  /** The revision now. */
  rev: number;
};

/** What several actions did in one step. */
export type CalledAll = {
  /** The number of the change, for taking it back. Null if nothing changed. */
  change: number | null;
  /** What the driver answered to each. */
  replies: unknown[];
  /** The revision now. */
  rev: number;
};

/** A call that goes on. */
export type CallNow = {
  /** Who said that they will not come, or left. */
  away: NodeId[];
  /** Who started it. */
  by: NodeId;
  /** Its ID. The next call there has another. */
  id: string;
  /** Where. */
  ref: Ref;
  /** Until when it rings. Null if it does not. */
  rings: number | null;
  /** When it started. */
  started: number;
  /** Goes up with every change, so that older news can be told from newer. */
  turn: number;
  /** Who is in it, in the order they came. */
  who: InCall[];
};

/** What happened while a device was away. */
export type CaughtUp = {
  /**
   * Whether what you may open or change may be different since, also
   * because time ran out, or because something was moved or put in the
   * trash together with a folder you cannot see. `items` cannot say what,
   * so look again at everything you keep.
   */
  access: boolean;
  /**
   * Every node in `items`, once, as it is now. One that is missing is
   * gone, or closed to you. Also the folders that something came into or went
   * out of, because they may be empty now, or not any more.
   */
  entries: Entry[];
  /** What happened. */
  items: Happened[];
  /**
   * The number this has everything up to, also if the last ones are not
   * for you to see. Send it as `after` for what comes next.
   */
  last: number;
  /**
   * Whether somebody else may have lost access to something you can open. A
   * server that is put back from a backup from before this has forgotten it,
   * and lets them in again. So whatever is missing there then must not go
   * back by itself, or they would see what they never could.
   */
  lost_access: boolean;
  /**
   * Stands for the change with the number `last`. Send it as `seen`,
   * together with that number.
   */
  mark: string;
  /** Whether there is more already. */
  more: boolean;
  /**
   * Whether the server was put back from a backup that does not have the
   * change you know. Then nothing is listed, and every revision you were told
   * may mean something else now. Look again at everything you keep. What is
   * missing here may be only on your device.
   */
  restored: boolean;
  /**
   * Another one each time the server starts. If it is not the one you know,
   * the same goes for what other answers told you since you last asked for
   * changes, because no number stands for that yet.
   */
  started: string;
};

/** One change. */
export type Change = {
  put: NodeRecord;
} | {
  patch: NodeRecord;
} | {
  remove: {
    /** Its ID. */
    id: string;
    /** The type of record. */
    kind: string;
  };
} | {
  contents: StoredBlob;
};

/** A record that changed. */
export type ChangedRecord = {
  /** Its ID. */
  id: string;
  /** The type of record. */
  kind: string;
  /** What it is now. Null if it was removed. */
  record: NodeRecord | null;
  /** The revision that changed it last. */
  rev: number;
};

/** Records that changed, for a device that keeps a copy. */
export type ChangedRecords = {
  /** The records. */
  items: ChangedRecord[];
  /** Whether there is more already. */
  more: boolean;
  /**
   * The revision this has everything up to. Send it as `after` for what
   * comes next.
   */
  rev: number;
};

/** What somebody chose for themselves. */
export type Choices = {
  /** What an Admin chose for everybody. It holds where `values` has nothing. */
  defaults: { [name: string]: unknown };
  /** The values, by name. What was never chosen is not in here. */
  values: { [name: string]: unknown };
};

/** A code that lets a program join. */
export type CodeToJoin = {
  /** The code, such as `7K3Q-M2ZD-81VX-R9TA-CW5E`. It is not shown again. */
  code: string;
  /** Something short to know the server by. The program shows the same. */
  server: string;
  /** Until when it works. */
  until: number;
};

/** A new connection, with the key to use it. */
export type Connected = {
  /** The connection. */
  connection: Connection;
  /** The key. It is shown once. */
  key: string;
};

/** Something that acts as an avatar: a browser, a device, a key or MCP. */
export type Connection = {
  /** For an SSH key, how `ssh-keygen -l` shows it: `SHA256:…`. */
  fingerprint?: string | null | undefined;
  /** Its ID. */
  id: string;
  /** What it is. */
  kind: ConnectionKind;
  /** What it may use. */
  limits: Limits;
  /** When. */
  made: number;
  /** Who connected it, which can be whoever looks after the avatar. */
  made_by: UserName;
  /** The name it was given. */
  name: string;
  /** Whether it works. One that was cut off can be let in again. */
  on: boolean;
  /** When it ends by itself. */
  until: number | null;
  /** When it was last used. */
  used: number | null;
  /** Whose avatar it uses. */
  user: UserName;
};

/** What a connection is. */
export type ConnectionKind = "mcp" | "key" | "device" | "browser" | "link";

/** The contents of a node, or of something in one. */
export type Contents = {
  /** The hash and full size, if they are stored as they are. */
  blob: StoredBlob | null;
  /** How many bytes follow. */
  bytes: number | null;
  /** A name for it as a file, with the ending. */
  name: string;
  /** The revision these are from. */
  rev: number | null;
  /**
   * The contents, if they are text, were not too long, and are not sent
   * next to this.
   */
  text: string | null;
};

/** Something that is copied. */
export type Copying = {
  /** When it began. */
  at: number;
  /** Whether it goes on. */
  busy: boolean;
  /** How many bytes were copied. */
  bytes: number;
  /** How many files are there already. */
  files: number;
  /** Its ID. */
  id: string;
  /** What was left out, and why. The first hundred. */
  left_out: LeftOut[];
  /** The names of what is copied. */
  names: string[];
  /** What is on its way right now. */
  now: string | null;
  /** The folder it goes to. */
  to: Ref;
  /** What that is called. */
  to_name: string;
  /** Why it ended before everything was copied. */
  why: string | null;
};

/** A node, by name. */
export type Crumb = {
  /** Its name. */
  name: string;
  /** The node. */
  ref: Ref;
};

/** A day of the week. */
export type Day = "monday" | "tuesday" | "wednesday" | "thursday" | "friday" | "saturday" | "sunday";

/** Everything there is to know about using a node. */
export type Description = {
  /** The actions you may use on it. */
  actions: string[];
  /** The node. */
  entry: Entry;
  /**
   * Its kind: records, actions with their input, and shapes. Null if the
   * driver is gone.
   */
  kind: Kind | null;
  /** The operations you may use on it. */
  operations: string[];
};

/** A node that is a program somewhere else. See `Kind::dials`. */
export type DialDef = {
  /**
   * The runner that hears what the program says about itself. In place of its memo it gets a `DialNews`, and nobody else
   * can give it one. It is one that runs when `Asked`.
   */
  news: string;
};

/** It worked, and there is nothing more to say. */
export type Done = { [none: string]: never };

/** A node, or something a driver lists inside one. */
export type Entry = {
  /**
   * The way to it, starting at the highest folder you can open. Names
   * above that are not told.
   */
  above: Crumb[];
  /**
   * How it is doing over there, if it is in a folder that is on another
   * server, or is such a folder.
   */
  away: Away | null;
  /** The size of its contents, if it has any. */
  bytes: number | null;
  /** When it, or something in it, last changed. */
  changed: number | null;
  /** Who changed it last. */
  changed_by: Who | null;
  /**
   * What else its driver says about it. Only for something a driver
   * lists.
   */
  facts: { [name: string]: unknown };
  /**
   * For a folder: whether you would find anything in it. Null if that is not
   * known, because nobody has looked into it on another server yet, and for
   * what a driver lists.
   */
  filled: boolean | null;
  /** The hash of its contents, so that a device knows whether it has them. */
  hash: string | null;
  /** Whether other nodes can be in it. */
  holds_nodes: boolean;
  /** The revision of the records in it, if it keeps any. */
  inside: number | null;
  /**
   * Its kind, from a driver's manifest. For something a driver lists,
   * `folder`, `file` or a word of the driver's own.
   */
  kind: string;
  /**
   * What you may do with it. Null if you can only see that it is there.
   * Then everything below is empty as well.
   */
  level: Level | null;
  /** Whether it is limited to its own list of people. */
  limited: boolean;
  /** Where it leads, if it is a link. */
  link: Ref | null;
  /** How it looks, if somebody chose that. See `customize`. */
  look: Look | null;
  /** When it was made. */
  made: number | null;
  /** Its name. */
  name: string;
  /** What to point at it with. */
  ref: Ref;
  /**
   * The revision of its place, settings, access and contents. Null for
   * something a driver lists.
   */
  rev: number | null;
  /**
   * Its size with everything in it. Null if there is something in it that
   * you may not open, because the number would tell.
   */
  total: number | null;
  /** Set if it is in the trash, by itself or with a folder it is in. */
  trashed: Trashed | null;
};

/** One part of a long list. */
export type EntryPage = {
  /** What is on this page. */
  items: Entry[];
  /** Send this as `after` to get the next page. Null at the end. */
  next: string | null;
};

/** Something that happens while you watch. */
export type Event = {
  /**
   * The folder it was in before, if it went to another one and was there for
   * you. There may be nothing left in that.
   */
  from?: NodeId | null | undefined;
  /** The change. */
  it: Happened;
  /** The folder it is in now, if you can open that. */
  parent: NodeId | null;
  type: "changed";
} | {
  /** Where. */
  ref: Ref;
  type: "here";
  /** Who. */
  who: Present[];
} | {
  /** Which message, from the manifest. */
  message: string;
  /** Where. */
  ref: Ref;
  type: "live";
  /** What it says. */
  values: { [name: string]: unknown };
  /** Who sent it. */
  who: Who;
} | {
  /** The call, or null if it is over. */
  call: CallNow | null;
  /** Where. */
  ref: Ref;
  type: "call";
} | {
  /** The node. */
  ref: Ref;
  type: "program";
} | {
  /** The connected folder. */
  ref: Ref;
  type: "away";
} | {
  /** The job. */
  id: string;
  /** The node it belongs to. */
  ref: Ref;
  type: "job";
} | {
  /** The notice. */
  it: Notice;
  type: "notice";
} | {
  type: "access";
} | {
  type: "people";
} | {
  type: "choices";
} | {
  type: "behind";
};

/** Something that does not work any more. */
export type Failing = {
  /** Since when. */
  since: number;
  /** Why, in words. */
  why: string;
};

/** One field of a record or of an action's input. */
export type FieldDef = {
  /** What it can hold. */
  holds: Holds;
  /** Permanent ID. */
  id: string;
  /** Whether finding and sorting records by it is fast. */
  indexed: boolean;
  /**
   * Whether the driver sets it by itself with every change, such as when a
   * record was last changed. It only keeps count, so undoing an older change
   * does not stop because it was set again since, and does not put it back.
   * Never for something people set, because undo would write over it without
   * a word.
   */
  keeps_count?: boolean | undefined;
  /** What people see. */
  name: string;
  /** Whether it must be there. */
  required: boolean;
  /**
   * Whether it is not stored, and `Driver::show` works
   * it out when somebody looks. Nobody can write it, and no query can ask for
   * it.
   */
  worked_out: boolean;
};

/** A file for a job. */
export type FileForJob = {
  /** The file. You need Read there. */
  from: Target;
  /** Where the job finds it, such as `src/main.rs`. */
  to: string;
};

/** One record, and when it was that way. */
export type Found = {
  /** The record. */
  record: NodeRecord;
  /** The revision of the records it is from. */
  rev: number;
};

/** A place that an avatar was given. */
export type Given = {
  /** The place. */
  entry: Entry;
  /** What they were given there. */
  share: Share;
};

/** One part of a long list. */
export type GivenPage = {
  /** What is on this page. */
  items: Given[];
  /** Send this as `after` to get the next page. Null at the end. */
  next: string | null;
};

/** Another device in the same network. */
export type Giver = {
  /** Where it listens, in networks that both are in. */
  at: string[];
  /** The public half of its key. Whoever answers has to have the other half. */
  key: string;
  /**
   * What to show it. It is for this file, you and that device, and worth
   * nothing to anybody else.
   */
  permit: string;
  /**
   * Take it only if it has all of it. Otherwise it may have begun to look for
   * it after you did, and be waiting for you.
   */
  whole: boolean;
};

/**
 * Something that happened: one entry in the history of a node, in the list
 * of activity, and in what a device reads to catch up.
 */
export type Happened = {
  /** When. */
  at: number;
  /** Whether you can take it back. */
  can_undo: boolean;
  /**
   * The number of the change, which only goes up. Null if something was
   * said and nothing changed.
   */
  change: number | null;
  /** What that was called. */
  name: string;
  /** What it happened to. */
  ref: Ref;
  /** The revision it made, for looking at how things were. */
  rev: number | null;
  /** The same in words. */
  said: Said[];
  /** What was changed. */
  what: What;
  /** Who did it. */
  who: Who;
};

/** One part of a long list. */
export type HappenedPage = {
  /** What is on this page. */
  items: Happened[];
  /** Send this as `after` to get the next page. Null at the end. */
  next: string | null;
};

/** Someone who has access. */
export type Has = {
  /** What they have from above. */
  above: Above | null;
  /**
   * Who looks after this avatar as long as nobody signs in to it. They can
   * connect to it, and so see what it sees.
   */
  connects: UserName[];
  /** What they were given at this very node. */
  here: Share | null;
  /** What they may do, all things together. */
  level: Level;
  /** This is their own folder, or is in it. */
  owner: boolean;
  /** Who. */
  user: UserName;
};

/** Whether a node is working. */
export type Health = "fine" | {
  working: {
    /** Such as `fetching mail`. */
    what: string;
  };
} | {
  stuck: {
    /** The ID of an action that would fix it. */
    fix: string | null;
    /** What is wrong, written for the person who can fix it. */
    why: string;
  };
};

/**
 * Text that must not end up in a log. It is sent like any other, so it belongs
 * in the input of an operation and never in an answer.
 */
export type Hidden = string;

/** Something that was found by its text. */
export type Hit = {
  /**
   * How many characters of its whole text come before that piece, counted
   * the same way. Null if it has no text.
   */
  at: number | null;
  /** Who wrote or sent it, or changed it last, if that is somebody here. */
  by: UserName | null;
  /** The node it is in, or is. */
  entry: Entry;
  /** Who it is from, if that is nobody here: a name, an address, or both. */
  from: string | null;
  /**
   * Where in that text the words are: the first character of each, and
   * the one after its last. Counted in units of UTF-16, as browsers do.
   */
  marks: [number, number][];
  /** Which page, slide or sheet the words are on, if it has any. */
  page: OnPage | null;
  /** Where it is. For a comment, the conversation it is in. */
  ref: Ref;
  /** The text around what was found, in one line. */
  text: string;
  /** What to show as its title. */
  title: string;
  /** Where in the title the words are, counted as in `marks`. */
  title_marks: [number, number][];
  /** When it happened or was written, if that means something. */
  when: number | null;
};

/** What a search found. */
export type Hits = {
  /** Best first. */
  items: Hit[];
  /** Send this as `after` to get the next page. Null at the end. */
  next: string | null;
  /**
   * Whether something that you can open, in the place you asked about, was
   * not read yet. Then nothing found does not mean that nothing is there.
   * Ask again in a moment.
   */
  reading: boolean;
};

/** What a field can hold. */
export type Holds = "text" | "number" | "bool" | "time" | "date" | "user" | "node" | "blob" | {
  one_of: string[];
} | {
  many: Holds;
} | "any" | "secret";

/** A file from another service, and what becomes of it here. */
export type Import = {
  /** When somebody last looked into it, started it or went on with it. */
  began: number;
  /** How much is done, out of `total`. */
  done: number;
  /** When all of it was done. */
  ended: number | null;
  /** The file. */
  file: Crumb;
  /** What is in the file, all together. */
  holds: ImportCount[];
  /** Its ID. */
  id: string;
  /** What does not come along, and why. */
  left: ImportLeft[];
  /** What was made. Everything else is in one of these. */
  made: Crumb[];
  /** What it will be called here, or is. */
  name: string;
  /** What each thing in it becomes. */
  parts: ImportPart[];
  /** The service it is from, such as `Slack`. Empty while that is not known. */
  service: string;
  /** How far it is. */
  state: ImportState;
  /** The folder it goes into, once that is chosen. */
  to: Ref | null;
  /** How much there is to do. */
  total: number;
  /** Why it stopped or cannot be read, in words. Null if nothing is wrong. */
  why: string | null;
  /** The other files that belong to it, if it came in several. */
  with: Crumb[];
};

/** How many there are of something, in words: 4,310 `messages`. */
export type ImportCount = {
  /** How many. */
  count: number;
  /** What. */
  what: string;
};

/** Something that is left out. */
export type ImportLeft = {
  /** How many of them, if somebody counted. */
  count: number | null;
  /** What, in words. */
  what: string;
  /** Why, or what happens with it instead. */
  why: string;
};

/** One thing in a file from another service. */
export type ImportPart = {
  /**
   * Whether it was closed to others there. Then it only comes along if
   * somebody asks for it, and never where others can read it.
   */
  closed: boolean;
  /** How much of it is done, out of `total`. */
  done: number;
  /** What is in it. */
  holds: ImportCount[];
  /** Its ID, to leave it out. */
  id: string;
  /** The kind of node it becomes. */
  kind: string;
  /** What it became. */
  made: Ref | null;
  /** Its name. */
  name: string;
  /** Whether it comes along, by what was chosen so far. */
  on: boolean;
  /** How much there is to do. */
  total: number;
};

/** How far an import is. */
export type ImportState = "reading" | "ready" | "running" | "stopped" | "done" | "failed";

/** Somebody who is in a call. */
export type InCall = {
  /** Whether others can see them. */
  camera: boolean;
  /** The screen they are in it with. */
  screen: string;
  /** Whether others can see their screen. */
  sharing: boolean;
  /** Since when. */
  since: number;
  /** Whether others can hear them. */
  sound: boolean;
  /** The AI, script or device, if it has a name. */
  through: Through | null;
  /** Who. */
  user: UserName;
};

/** A way in for someone who cannot sign in yet. */
export type Invitation = {
  /** The secret part of the link. It is shown once and works once. */
  code: string;
  /** When it stops working. */
  until: number;
  /** Whose avatar it opens. */
  user: User;
};

/** How a field is compared with a value. */
export type Is = "equal" | "not" | "one_of" | "below" | "at_least" | "has" | "missing" | "there";

/** Something that runs on a computer, or did, or will. */
export type Job = {
  /** Its program, if it has no script. */
  args: string[];
  /** When it was started. */
  asked: number;
  /**
   * Whether its node started it by itself, such as after a change, and not a
   * person.
   */
  automatic: boolean;
  /** The only computer it may run on, if you can see that. */
  computer: Crumb | null;
  /** How many cores it needs. */
  cores: number;
  /** When it will be tried again, if it waits for that. */
  due: number | null;
  /** When it was over. */
  ended: number | null;
  /** What it finds in its environment. */
  env: { [name: string]: string };
  /** Its files, by where it finds them. */
  files: string[];
  /** Its ID. */
  id: string;
  /** The image it runs in. */
  image: string | null;
  /** Which files it leaves to keep. */
  keep: string[];
  /** Where those are, once it worked. */
  left: Ref[];
  /** After how many seconds it is ended. */
  limit: number;
  /** How much memory it needs, in bytes. */
  memory: number | null;
  /** The node it belongs to. */
  ref: Ref;
  /** Its script. */
  run: string | null;
  /** What its secrets are called. */
  secrets: string[];
  /** Where it is. */
  state: JobState;
  /** The tags it needs. */
  tags: string[];
  /** What it is called. */
  title: string;
  /** How often it is tried, all in all. */
  tries: number;
  /** Each time that a computer tried, the first one first. */
  turns: JobTurn[];
  /** Whom it runs for. */
  who: Who;
  /** Why it waits, or what went wrong. */
  why: string | null;
  /** Whether you may stop it and run it again. */
  yours: boolean;
};

/** One part of a long list. */
export type JobPage = {
  /** What is on this page. */
  items: Job[];
  /** Send this as `after` to get the next page. Null at the end. */
  next: string | null;
};

/** Where a job is. */
export type JobState = "waiting" | "running" | "done" | "failed" | "stopped";

/** One time that a computer tried a job. */
export type JobTurn = {
  /** When it began. */
  began: number;
  /** What the program gave back at its end. 0 means that it worked. */
  code: number | null;
  /** Where, if you can see that computer. */
  computer: Crumb | null;
  /** When it was over. */
  ended: number | null;
  /** Whether the computer went away in the middle. */
  lost: boolean;
  /** Whether the computer did not want it, which does not count as a try. */
  refused: boolean;
  /** Its number, from 1. */
  turn: number;
  /** What there is to say about it. */
  why: string | null;
};

/** You are in a call. */
export type Joined = {
  /** The call, with you in it. */
  call: CallNow;
  /**
   * A way through this server, for people who cannot reach each other
   * directly. Null if whoever runs it did not turn that on.
   */
  relay: Relay | null;
};

/** One kind of node. Start from `Kind::new` and fill in what it has. */
export type Kind = {
  /** What people, programs and AIs can do to it. */
  actions: ActionDef[];
  /** What can show up in its activity. */
  activity: ActivityDef[];
  /**
   * For a kind that does things in other nodes, such as an automation: the
   * types of record that say what it does. It only does so for somebody who
   * stands behind it, and only as long as these
   * records are exactly what they were at that moment.
   */
  acts_by?: string[] | undefined;
  /** Where the truth is. */
  backing: Backing;
  /**
   * Whether people can call each other here, with sound and pictures. The core
   * keeps track of who is in a call, and the driver hears of it once it is
   * over.
   */
  calls?: CallDef | null | undefined;
  /**
   * For `SyncWay::Own`: names that a backup copies last, because what is beside
   * them points at them. This counts in the folder of the node and in every
   * folder below it. No action or runner runs on the node during the copy.
   */
  copy_last: string[];
  /**
   * For a kind whose fields people define: the type of record that says what
   * they are. `Driver::kind` turns those records into
   * the kind of that one node.
   */
  defined_by: string | null;
  /**
   * Whether a node of this kind is a program somewhere else, such as one on
   * another computer, that dials in and stays connected. The core lets it in
   * with a code, knows it by its key from then on, and passes streams between
   * it and whoever has Write.
   */
  dials?: DialDef | null | undefined;
  /**
   * Whether what is in one of these is a folder on another server. Its files and
   * folders are ordinary nodes, and the core keeps them in step with what the
   * driver finds over there, see `Elsewhere`. Only for a
   * kind that `holds_nodes`.
   *
   * Making one takes its `settings`, and only an Admin of the
   * node sees them later.
   */
  elsewhere?: boolean | undefined;
  /**
   * File endings this kind owns. For a kind that is one file, a file with one
   * of them becomes a node of this kind when somebody brings it in. For any
   * other kind the file stays a file, byte for byte, and apps offer to make
   * one of these from it.
   */
  extensions: string[];
  /**
   * Whether other nodes can be put in one of these, as in a folder. A kind that
   * does may have no records of its own.
   */
  holds_nodes: boolean;
  /** Unique across all drivers, such as `calendar`. */
  id: string;
  /**
   * What making one takes, checked and drawn like the input of an action. An
   * uploaded file is a `Holds::Blob`. Without any of these, whatever
   * somebody sends goes to `Driver::create` as it is,
   * and no upload is kept for it.
   */
  input: FieldDef[];
  /** Messages between people who have the node open that nobody saves. */
  live: LiveDef[];
  /** What people call one of these. */
  name: string;
  /** What it can tell people. */
  notices: NoticeDef[];
  /** The shared shapes it fits, which is how apps find it. */
  provides: Provides[];
  /** The records kept inside. Only for `SyncWay::Records`. */
  records: RecordDef[];
  /** Work it does by itself. */
  runners: RunnerDef[];
  /**
   * What an Admin of the node can set, checked and drawn like the input of an
   * action. Read with `Cx::settings`.
   */
  settings: FieldDef[];
  /** How copies on devices stay in step. */
  sync: SyncWay;
  /**
   * Whether nodes of this kind stay out of lists such as "Shared with me",
   * because an app of their own shows them, such as a direct message.
   * Nobody is told that one was shared with them. Whoever cannot see the folder
   * it is in sees it under the names of the other people in it.
   */
  tucked: boolean;
};

/** Bytes under one label. */
export type Label = {
  /** What the driver called them. */
  label: string;
  /** What is there now. */
  now: number;
  /** What only older versions still have. */
  old: number;
};

/** Something that could not be copied. */
export type LeftOut = {
  /** Its path, from what was copied. */
  path: string;
  /** Why. */
  why: string;
};

/** Access levels, lowest first. */
export type Level = "read" | "write" | "admin";

/**
 * What someone chose for a key of theirs, for a script or another program. It
 * never has more than the avatar it belongs to. What comes over MCP has no limits
 * of its own: for less, there is another avatar.
 */
export type Limits = {
  /** The most it may do anywhere. */
  level: Level;
  /**
   * The folders it may use, with everything in them. `None` is everything the
   * avatar can reach, now and later.
   */
  only: NodeId[] | null;
};

/**
 * A message between people who have the same node open, such as "typing".
 * Nobody saves it, and the driver never sees it. The core passes it on.
 */
export type LiveDef = {
  /** Unique inside the kind, such as `typing`. */
  id: string;
  /**
   * The lowest level that may send it. Everyone who can open the node gets
   * it.
   */
  needs: Level;
};

/**
 * How a node looks to everybody who sees it, where somebody chose that. It has an
 * emoji or a picture, and never both.
 */
export type Look = {
  /** Its color. */
  color: Shade | null;
  /** One emoji, in front of its name. */
  emoji: string | null;
  /**
   * A small picture, as a blob. Read it with `read`, the node as `ref` and this
   * as `blob`.
   */
  picture: string | null;
};

/** Something that was made. */
export type Made = {
  /** The new node. */
  entry: Entry;
  /** What its driver had to say. */
  reply: unknown;
};

/**
 * Everything a driver adds, as plain data. The API, CLI, MCP tools, menus and
 * logs are built from this without calling the driver.
 */
export type Manifest = {
  /** The `CONTRACT` it was written for. */
  contract: number;
  /** A short unique ID, such as `calendar`. */
  id: string;
  /** The kinds of node it adds. */
  kinds: Kind[];
  /** The driver's own version. */
  version: string;
};

/** Who you are here. */
export type Me = {
  /** What you may do at the top. Null if you can only open things deeper. */
  level: Level | null;
  /** Who you really are, while you act as someone else. */
  really: UserName | null;
  /** How programs get in over SSH. Null if this server does not listen for it. */
  ssh: OverSsh | null;
  /** What you are using. */
  through: Connection | null;
  /** The top of the tree. */
  top: Crumb;
  /** Notices you have not seen. */
  unseen: number;
  /** Your avatar. */
  user: User;
  /** The folder everybody's avatar is in. */
  users: Ref;
  /**
   * The time zone of your avatar, such as `Europe/Berlin`. It counts for
   * what happens while you are away, such as reminders. For what you do
   * yourself, that of your device counts.
   */
  zone: string;
  /** Whether you chose it. If not, it follows the device you used last. */
  zone_chosen: boolean;
};

/** What came of changes that were made somewhere else. */
export type Merged = {
  /**
   * Records that were to be removed and are still there, because somebody
   * had changed them since. An edit is worth more than a removal by a
   * device that did not know of it.
   */
  kept: Ref[];
  /**
   * Values that somebody else had changed in the meantime. The ones that
   * were sent took their place, because they came last.
   */
  replaced: Replaced[];
  /** The revision now. */
  rev: number;
};

/** What a device hears that said where it is. */
export type Met = {
  /**
   * Whether somebody else is in the same network. Otherwise there is no
   * reason to listen.
   */
  near: boolean;
  /**
   * Whether devices may pass anything to each other here. An Admin can turn
   * that off for everybody.
   */
  on: boolean;
};

/** Who may have what is in a file. */
export type Nearby = {
  /** Whom to ask, the best first. */
  from: Giver[];
  /** How long each piece is, in bytes. The last one is shorter. */
  piece: number;
};

/** The permanent ID of a node or an avatar. */
export type NodeId = string;

/** One record inside a node, such as an event. */
export type NodeRecord = {
  /** Its values. */
  fields: { [name: string]: unknown };
  /** Unique inside the node. */
  id: string;
  /** The type of record, from the manifest. */
  kind: string;
};

/** Some records. */
export type NodeRecords = {
  /** The records. */
  items: NodeRecord[];
  /** Whether there are more after the last one. */
  more: boolean;
  /** The revision they are from. */
  rev: number;
};

/** Something you should know. */
export type Notice = {
  /** When it last happened. */
  at: number;
  /**
   * A file that came with it, such as an invitation. Read it with
   * `read_notice`.
   */
  file: StoredBlob | null;
  /** Its ID. */
  id: string;
  /**
   * The kind of node that is. Null for what is about no kind in particular: who asks for access, and what you cannot open any
   * more. An app for one job shows those of its own kinds, and the app with
   * everything shows all.
   */
  kind: string | null;
  /** What that is called. */
  name: string | null;
  /** It came while you wanted to have quiet. Show it, and make no sound. */
  quiet: boolean;
  /** What it is about. */
  ref: Ref | null;
  /** The same in words. */
  said: Said;
  /** Whether you have seen it. */
  seen: boolean;
  /** How often. Ten times the same is one notice. */
  times: number;
  /** What happened. */
  what: NoticeKind;
  /** Who caused it, if someone did. */
  who: Who | null;
};

/** Something a node can tell people. */
export type NoticeDef = {
  /** Unique inside the kind, such as `mentioned`. */
  id: string;
  /**
   * Whether it also reaches somebody who cannot open the node, such as an
   * invitation. They get what is in the notice and nothing else.
   */
  reaches: boolean;
  /**
   * What people see: `{who} mentioned you: {text}`. A value that holds a
   * avatar is shown as their name.
   */
  text: string;
};

/** What a notice is about. */
export type NoticeKind = "asked" | "shared" | "mentioned" | "commented" | "impersonated" | "transferred" | "filling" | "stuck" | "away" | "driver";

/** One part of a long list. */
export type NoticePage = {
  /** What is on this page. */
  items: Notice[];
  /** Send this as `after` to get the next page. Null at the end. */
  next: string | null;
};

/** What someone is told about, and when. */
export type NoticeSettings = {
  /** The hours that are quiet every week. */
  hours: QuietHours[];
  /** Nodes with a choice of their own. */
  nodes: Silenced[];
  /** Quiet until then. */
  until: number | null;
  /** The time zone they are in. `UTC` until an app has said another one. */
  zone: string;
};

/** One of several actions in one step. */
export type OneCall = {
  /** The action. */
  action: string;
  /** What the action asks for. */
  input?: { [name: string]: unknown } | undefined;
  /**
   * A name for what it answers, such as `list`. A later call can say
   * `@list` in place of a text, or `@list.id` for a part of the answer.
   */
  name?: string | null | undefined;
  /** The ID of the record to use it on, if it works on records. */
  on?: string | null | undefined;
};

/** One test on a field. */
export type Only = {
  /** The field, or `@id` for the ID of the record. */
  field: string;
  /** How to compare. */
  is: Is;
  /** What to compare with. Not used by `missing` and `there`. */
  value?: unknown | undefined;
};

/** A page, slide or sheet of something long. */
export type OnPage = {
  /** What it is called, such as `Page 4` or `Costs`. */
  name: string;
  /** Counted from 1. */
  number: number;
};

/**
 * Someone opened something. Opening it again within a few minutes counts
 * in the same line.
 */
export type Opened = {
  /** When first. */
  at: number;
  /**
   * What they did with it, such as `copied something`, if that is more than
   * opening it.
   */
  did: string | null;
  /** When last. */
  last: number;
  /** What it is called. */
  name: string;
  /** What was opened. */
  ref: Ref;
  /** How often. */
  times: number;
  /** Who opened it. */
  who: Who;
};

/** A folder in which somebody opened things. */
export type OpenedIn = {
  /** The folder, or something else that holds more than one thing. */
  folder: Crumb;
  /** When last. */
  last: number;
  /** How often they opened it, or anything in it. */
  times: number;
};

/** One part of a long list. */
export type OpenedPage = {
  /** What is on this page. */
  items: Opened[];
  /** Send this as `after` to get the next page. Null at the end. */
  next: string | null;
};

/** A link that shows something to anybody who has it. */
export type OpenLink = {
  /** Who made it. It ends when they are not an Admin there any more. */
  by: UserName;
  /** Its ID. The link itself was only shown once. */
  id: string;
  /** When. */
  made: number;
  /** The name it was given. */
  name: string;
  /**
   * What it leads to: this node, or a folder that this is in. Null for a
   * folder above that whoever asks cannot open.
   */
  to: Crumb | null;
  /** When it ends by itself. */
  until: number | null;
  /** When somebody last used it. */
  used: number | null;
};

/** A terminal that somebody has open. */
export type OpenTerminal = {
  /** When it was opened. */
  at: number;
  /** Its ID, for coming back to it. */
  id: string;
  /** Whether somebody looks at it right now. */
  looking: boolean;
  /** What the program in it calls itself. */
  title: string;
  /** Its ID for `end_use`. */
  use: string;
  /** When somebody last typed in it. */
  used: number;
};

/** How programs get in over SSH. */
export type OverSsh = {
  /** What `ssh` shows the first time, to compare: `SHA256:…`. */
  fingerprint: string;
  /** The public key of the server, for a `known_hosts` file. */
  key: string;
  /** The port, at the same name as everything else. */
  port: number;
};

/** Words in a text that somebody wrote about. */
export type Passage = {
  /**
   * Where they are now. Null if they are gone. They are found again if
   * somebody puts them back.
   */
  at: Span | null;
  /** The words, as they were then. */
  quote: string;
  /**
   * The revision of the contents that this is true for. Null for something
   * a driver lists.
   */
  rev: number | null;
};

/** The hashes of some pieces, in order. */
export type PieceList = {
  /** SHA-256 of each, as 64 letters and digits. */
  hashes: string[];
  /** Whether there are more, now or in a moment. */
  more: boolean;
};

/**
 * Where a record stood in sorted results. It stays valid when that record is
 * changed or removed, so reading page by page never starts over, and never
 * skips or repeats a record that stayed where it was.
 */
export type Place = {
  /** The record's ID. */
  id: string;
  /** The values of the fields the results are sorted by. */
  values: unknown[];
};

/** Someone who is looking at a node right now. */
export type Present = {
  /** Where in it they are, such as a place in a text. */
  place: unknown;
  /** One screen. The same person can have two. */
  screen: string;
  /** Since when. */
  since: number;
  /** The AI, script or device, if it has a name. */
  through: Through | null;
  /** Who. */
  user: UserName;
};

/** A piece of what a job printed. */
export type Printed = {
  /** Where it begins. 0 is the very first letter. */
  from: number;
  /** Send this as `after` to go on. */
  next: number;
  /** Whether there is nothing more to come. */
  over: boolean;
  /** Where the job is by now. */
  state: JobState;
  /** The text. */
  text: string;
  /** Which try it is from. 0 if there was none yet. */
  turn: number;
};

/** A program that stands for a node. */
export type Program = {
  /** Whether it is connected right now. */
  here: boolean;
  /** Whether one has joined. Without that, it waits for a code to be used. */
  joined: boolean;
  /** The node. */
  ref: Ref;
  /**
   * Since when it is connected, or when it was last heard of. Null if it
   * never was.
   */
  since: number | null;
  /** What people are doing with it right now. Empty without Write. */
  uses: UseOf[];
  /** Why it is not there, if that is known. */
  why: string | null;
};

/**
 * Says that a type of record fits a shape other code knows, such as `events`.
 * The Calendar app looks for `events` and never for a particular driver.
 */
export type Provides = {
  /** The shape's field on the left, this record's field on the right. */
  fields: { [name: string]: string };
  /** The type of record that fits it. */
  record: string;
  /** The shape, such as `events`. */
  shape: string;
};

/**
 * Which records to fetch, in what order.
 *
 * Every store gives the same answer, however it gets there. A test on, or a sort by,
 * an indexed field is fast. Anything else looks at every record of the type.
 */
export type Query = {
  /**
   * Skip everything up to and including this place. For the next page, use
   * the place of the last record on this one.
   */
  after?: Place | null | undefined;
  /** The type of record. */
  kind?: string | undefined;
  /** How many at most. */
  limit?: number | undefined;
  /** All of these must hold. */
  only?: Test[] | undefined;
  /** Sorted by the first, then the next, and by ID in the end. */
  sort?: Sort[] | undefined;
};

/** Hours that are quiet every week. */
export type QuietHours = {
  /** The days on which they start. */
  days: Day[];
  /** When they start, in minutes after midnight. */
  from: number;
  /** When they end. Earlier than `from` means the next morning. */
  to: number;
};

/** What became of a command. */
export type Ran = {
  /** What it gave back at its end. 0 means that it worked. Null if it was ended. */
  code: number | null;
  /** Whether there was more than fits. Then a part in the middle is missing. */
  cut: boolean;
  /** What it printed as complaints. */
  errors: string;
  /** What it printed. */
  out: string;
  /** What there is to say about its end. */
  why: string | null;
};

/** One emoji on something somebody said. */
export type Reaction = {
  /** The emoji. */
  emoji: string;
  /** Who put it there, the first one first. */
  who: UserName[];
};

/** One type of record inside a node, such as an event in a calendar. */
export type RecordDef = {
  /**
   * Whether these never leave the server by themselves. Only the driver reads
   * them, and gives out what its actions want to. No query, count, history,
   * search, sync, export or comment reaches one, and asking for one that is
   * there and for one that is not gives the same answer. For what must not lie
   * around, such as the entries of a vault. What is in them belongs through
   * `Cx::seal` first.
   */
  closed?: boolean | undefined;
  /** Its fields. IDs are permanent, names are not. */
  fields: FieldDef[];
  /**
   * The ending of the file that stands for one of these on disk, such as
   * `ics`. The driver then turns records into files and back with
   * `export` and
   * `import`.
   */
  file: string | null;
  /** Unique inside the kind, such as `event`. */
  id: string;
  /**
   * The field with the avatar that each of these is about, for what everyone
   * sees and only that avatar says: whether they come, a vote, a reaction, a
   * review. That avatar may add, change and remove it with no more than Read,
   * as long as the field names them before and after. It has to be filled in,
   * unless this is what an action adds by link: what came
   * from somebody without an avatar here is of nobody.
   */
  of: string | null;
  /**
   * Whether each of these belongs to one person and nobody else sees it,
   * such as how far they have read, or a draft. A driver only ever gets the
   * caller's own. Changing them needs no more than Read, and is not
   * mentioned in the activity list.
   */
  personal: boolean;
};

/** A stable pointer to a node, or to something in it. Survives renaming and moving. */
export type Ref = `node:${string}`;

/**
 * How to pass sound and pictures through this server. This is what browsers
 * call a TURN server. It works for as long as you are in the call.
 */
export type Relay = {
  /** The password that goes with it. */
  credential: string;
  /** Its addresses, such as `turn:black.example:3478?transport=udp`. */
  urls: string[];
  /** The name to use, only for you and this call. */
  username: string;
};

/** One thing somebody said. */
export type Remark = {
  /** When. */
  at: number;
  /** Avatars it mentions who cannot open this. They were not told. */
  cannot_open: UserName[];
  /** When it was last changed. */
  edited: number | null;
  /** Its ID. */
  id: string;
  /** Emojis people put on it, in the order they were first used. */
  reactions: Reaction[];
  /** The text. Refs in it are links, and a ref to an avatar mentions them. */
  text: string;
  /** Who said it. */
  who: Who;
};

/** What removing an avatar did, or would do. */
export type Removal = {
  /**
   * Where they were Admin, and the other person is now. Not at the top and
   * not in the folders of other people.
   */
  admin_of: Crumb[];
  /** The avatars that lost something that way. */
  avatars: UserName[];
  /** What all of it takes up. */
  bytes: number;
  /** How many more of those there are that you cannot open. */
  closed: number;
  /**
   * How many browsers, devices and keys were cut off. Also what they had
   * connected to avatars they looked after, because they still have those
   * keys.
   */
  connections: number;
  /**
   * The folder with their things. Null if there were none, and in a
   * preview.
   */
  folder: Entry | null;
  /** How many things had been shared with them. All of that has ended. */
  shares: number;
  /** How many things are straight in it. */
  things: number;
  /** Who has their things now. */
  to: UserName;
  /** Who was removed. */
  user: UserName;
};

/** A value that gave way to a later one. */
export type Replaced = {
  /** Who had set it. */
  by: Who;
  /** The field. */
  field: string;
  /** The record. */
  ref: Ref;
  /** What it was. */
  was: unknown;
};

/** Who marked a conversation as done. */
export type Resolved = {
  /** When. */
  at: number;
  /** Who. */
  who: Who;
};

/** Work a node does by itself. */
export type RunnerDef = {
  /**
   * For `SyncWay::Own`: runs beside everything else on the folder, in place
   * of keeping everybody waiting until it is done. For something long that
   * only reads the folder, such as copying it to another server.
   *
   * It must not change anything in the folder. What it returns, or saves on
   * the way, is saved between two turns, and refused if somebody changed one
   * of those records since the run began. Then it is asked again.
   *
   * It is cut off wherever it is, and asked again soon, when the node is
   * settled. In the trash it rests. For any other way of syncing this changes
   * nothing, because nobody takes turns there.
   */
  beside?: boolean | undefined;
  /** Unique inside the kind, such as `fetch`. */
  id: string;
  /** When it runs. */
  when: When;
  /**
   * What it returns depends on everything in the node, as with an action. If
   * anything changed since the run began, nothing is saved and it runs again
   * at once. Without this, only the records it changes are looked at, which is
   * right for something long, such as fetching mail while people read.
   *
   * It is needed wherever a runner works something out of the rest, such as
   * the next free number. Such a run should be quick, does nothing outside,
   * and saves only once, at its end.
   */
  whole?: boolean | undefined;
};

/**
 * A sentence about something that happened, in parts, so that every reader
 * sees times in their own time zone and people by their name now.
 */
export type Said = {
  /** What the values are, where that is known and not plain text. */
  holds: { [name: string]: Holds };
  /** Which sentence, for programs. */
  id: string;
  /**
   * What follows after the name of whoever did it, with places for
   * values: `moved {title} to {start}`.
   */
  text: string;
  /** The values. */
  values: { [name: string]: unknown };
  /**
   * Who did it, if that is somebody else than who the whole change is by.
   * It happens when two people change what is in one folder at the same
   * moment.
   */
  who?: Who | null | undefined;
};

/** Something to do with the mouse or the keyboard of a computer. */
export type ScreenAct = {
  /** `left`, `middle` or `right`. Left out, the left one. */
  button?: string | null | undefined;
  do: "click";
  /** How many times, such as 2. Left out, once. */
  times?: number | null | undefined;
  /** From the left. */
  x: number;
  /** From the top. */
  y: number;
} | {
  do: "move";
  /** From the left. */
  x: number;
  /** From the top. */
  y: number;
} | {
  do: "drag";
  /** Where it ends, from the left. */
  to_x: number;
  /** From the top. */
  to_y: number;
  /** Where it begins, from the left. */
  x: number;
  /** From the top. */
  y: number;
} | {
  do: "scroll";
  /** How many steps down, or up if it is less than 0. */
  down: number;
  /** From the left. */
  x: number;
  /** From the top. */
  y: number;
} | {
  do: "type";
  /** The text. */
  text: string;
} | {
  do: "press";
  /** Such as `Enter`, `Control+c` or `Alt+Shift+Tab`. */
  keys: string;
} | {
  do: "wait";
  /** So many milliseconds, 10,000 at most. */
  milliseconds: number;
};

/** A picture of a screen. */
export type ScreenShot = {
  /** How high. */
  height: number;
  /** What is missing over there, such as something that macOS does not allow yet. */
  lacks: string | null;
  /** The picture, as a PNG in Base64. */
  picture: string;
  /** Which one this is. */
  screen: number;
  /** What all the screens are called. */
  screens: string[];
  /** How wide the picture is, in dots. */
  width: number;
};

/** The settings of a node. */
export type Settings = {
  /** What its driver uses. */
  own: unknown;
  /** The most that may be in it, in bytes. Null for no limit of its own. */
  quota: number | null;
  /** The revision they belong to. */
  rev: number;
  /**
   * Servers in private networks that drivers may connect to. Only the top
   * of the organization has them, and only its Admins see them.
   */
  servers: string[];
};

/**
 * A color without how light it is. That is for whoever shows it to work out, so
 * that it can be seen on what is behind it.
 */
export type Shade = {
  /** The hue in degrees, up to 359, as in OKLCH: 30 is red, 145 green and 260 blue. */
  hue: number;
  /** How much of it there is, up to 100. With 0 there is no color. */
  saturation: number;
};

/** What one avatar was given at one node. */
export type Share = {
  /** Their level. */
  level: Level;
  /**
   * Only this folder. What is straight inside is open too, and folders in it
   * stay closed.
   */
  only_here: boolean;
  /** When it ends by itself. */
  until: number | null;
};

/** What somebody showed a device, to get something from it. */
export type Shown = {
  /** The public half of the key they came with. */
  key: string;
  /** The permit. */
  permit: string;
};

/** A choice about one node and everything in it. */
export type Silenced = {
  /** The node. */
  node: Crumb;
  /** What still gets through. */
  tell: Tell;
};

/** Something in a folder, and what it takes up. */
export type Size = {
  /** Everything in it together, old versions too. */
  bytes: number;
  /** Its name. */
  name: string;
  /** The node. */
  ref: Ref;
};

/** Why something was not undone. */
export type Skip = {
  /** When. */
  at: number;
  /** Who. */
  who: Who;
  why: "changed_since";
} | {
  why: "cannot_be_undone";
} | {
  why: "no_access";
} | {
  why: "gone";
};

/** Something that was not undone. */
export type Skipped = {
  /** The change. */
  change: number;
  /** What that is called. */
  name: string;
  /** What it had changed. */
  ref: Ref;
  /** Why it was left alone. */
  why: Skip;
};

/** One field to sort by. */
export type Sort = {
  /** Highest or newest first. What has no value comes last then. */
  down?: boolean | undefined;
  /**
   * What has no value comes last, also when sorting upward. Otherwise it
   * comes first there.
   */
  empty_last?: boolean | undefined;
  /** The field. */
  field: string;
};

/**
 * A part of a text. Positions count like in JavaScript, with one for the end
 * of a line.
 */
export type Span = {
  /** Whether the words are different from what they were. */
  changed: boolean;
  /** Where it starts. */
  from: number;
  /** The line it starts in, from 1. */
  line: number;
  /** Where it ends. */
  to: number;
  /** The line it ends in. */
  to_line: number;
};

/** A number only the driver knows. */
export type Stat = {
  /** How many. */
  count: number;
  /** A permanent ID, such as `unread`. */
  id: string;
  /** What people see. */
  name: string;
};

/** How a node is doing. */
export type Status = {
  /** Whether it works. */
  health: Health;
  /** Numbers its driver knows, such as how much is unread. */
  stats: Stat[];
};

/** Saved bytes. Returned by `Cx::put_blob`. */
export type StoredBlob = {
  /** How big it is. */
  bytes: number;
  /** The hash of the contents. */
  id: string;
};

/** What to suggest names of. */
export type Suggested = "all" | "nodes" | "folders" | "people";

/** A name that fits what was typed. */
export type Suggestion = {
  /**
   * The way to it, starting at the highest folder you can open. Empty for
   * a person.
   */
  above: Crumb[];
  /** For a folder: whether you would find anything in it. */
  filled: boolean | null;
  /** Its kind. Empty for a person. */
  kind: string;
  /** How it looks, if somebody chose that. */
  look: Look | null;
  /**
   * Where in the name the letters are that were typed. The first of each,
   * and the one after its last, in units of UTF-16.
   */
  marks: [number, number][];
  /** Its name, or what people call them. */
  name: string;
  /** The node. For a person, their folder. */
  ref: Ref;
  /** Who it is, if it is an avatar. */
  user: UserName | null;
};

/** How copies on devices stay in step. */
export type SyncWay = "file" | "records" | "own";

/** How many records have one value, and what some of their numbers add up to. */
export type Tally = {
  /** How many there are. */
  count: number;
  /**
   * The sums, in the order they were asked for. Anything that is not a
   * number counts as nothing.
   */
  sums: number[];
  /**
   * The value they share. Null for those without one, and for everything
   * together when nothing was asked to group by.
   */
  value: unknown;
};

/** A ref, such as node:k29x, or a path, such as /projects/api. */
export type Target = string;

/** What someone is told about a node. */
export type Tell = "all" | "mine" | "nothing";

/** Something that holds for a record or not. */
export type Test = Only | {
  /** The tests. */
  all: Test[];
} | {
  /** The tests. */
  any: Test[];
} | {
  /** The tests. */
  none: Test[];
};

/**
 * A conversation about a node, or about a place in one. A ref to it is
 * `node:k29x#_talk/` and its ID.
 */
export type Thread = {
  /** Its ID. */
  id: string;
  /** The words it is about, if it is about some, and where they are now. */
  passage: Passage | null;
  /**
   * Where in the contents, as it was sent: a passage, a point in a picture.
   * Its meaning is agreed between the screens that show this kind.
   */
  place: unknown;
  /** What it is about. */
  ref: Ref;
  /** What was said, oldest first. */
  remarks: Remark[];
  /** Set once somebody marked it as done. */
  resolved: Resolved | null;
  /** The revision of the contents it was written about. */
  rev: number | null;
};

/** One part of a long list. */
export type ThreadPage = {
  /** What is on this page. */
  items: Thread[];
  /** Send this as `after` to get the next page. Null at the end. */
  next: string | null;
};

/** A connection, by name. */
export type Through = {
  /** The connection. */
  id: string;
  /** The name it was given, such as `Claude on my laptop`. */
  name: string;
};

/** How something got into the trash. */
export type Trashed = {
  /** When. */
  at: number;
  /** Who put it there. */
  by: Who;
};

/** Whether an action can be taken back. */
export type Undo = "automatic" | "driver" | "never";

/** What came of taking changes back. */
export type Undone = {
  /**
   * The changes this made in turn. Undoing those puts everything back.
   * Empty if it was only a preview.
   */
  by: number[];
  /** The changes that were taken back, by number. */
  changes: number[];
  /** What was left as it is, and why. */
  skipped: Skipped[];
};

/** How far an upload in parts has come. */
export type Uploaded = {
  /** What to mention it by, once all of it is there. */
  blob: StoredBlob | null;
  /** How many bytes are there. Send what comes after them. */
  have: number;
};

/** What a node takes up, with everything in it. */
export type Usage = {
  /** What is straight inside, largest first. */
  inside: Size[];
  /** The same by label, such as `attachments`, largest first. */
  labels: Label[];
  /** What is there now, in bytes. */
  now: number;
  /** What only older versions still have. */
  old: number;
  /** The most it may take up. Null for no limit of its own. */
  quota: number | null;
  /** The node. */
  ref: Ref;
  /** What is in the trash. */
  trash: number;
};

/** Something that somebody does or did with a program. */
export type UseOf = {
  /** What it was for, if that is something you can look at. */
  about: string | null;
  /** When it began. */
  at: number;
  /** When it was over. Null while it goes on. */
  ended: number | null;
  /** How it ended, if there is something to say about that. */
  how: string | null;
  /** Its ID, for `end_use`. */
  id: string;
  /** What for, such as `terminal`. */
  what: string;
  /** Who. */
  who: Who;
};

/** One part of a long list. */
export type UseOfPage = {
  /** What is on this page. */
  items: UseOf[];
  /** Send this as `after` to get the next page. Null at the end. */
  next: string | null;
};

/**
 * An avatar: somebody in the organization. A person signs in to it, or an AI
 * connects to it over MCP, or both. That makes no difference to anything
 * else.
 */
export type User = {
  /**
   * Who looks after it as long as nobody signs in to it. They can connect to
   * it, and so see what it sees.
   */
  connects: UserName[];
  /** The name of its folder, which a person also signs in with. */
  handle: string;
  /** Its ID. Its folder is the node with the same ID. */
  id: NodeId;
  /** When it was made. */
  made: number;
  /** Whether something is connected to it over MCP. */
  mcp: boolean;
  /** What people call it. */
  name: string;
  /** Whether a person can sign in to it. */
  person: boolean;
  /**
   * A picture, as a blob. Read it with `read`, the avatar as `ref` and this
   * as `blob`.
   */
  picture: string | null;
  /**
   * Whether they want to have quiet right now. Notices reach them without
   * a sound.
   */
  quiet: boolean;
  /**
   * Since when it is the person who signs in to it now, if one does. Before
   * that it was somebody else, or nobody.
   */
  since: number | null;
  /** Whether it can be used. */
  state: UserState;
  /** What they say they are up to, until it ends. */
  status: UserStatus | null;
};

/** An avatar, by name. */
export type UserName = {
  /** Its ID. */
  id: NodeId;
  /** What people call it. */
  name: string;
};

/** One part of a long list. */
export type UserPage = {
  /** What is on this page. */
  items: User[];
  /** Send this as `after` to get the next page. Null at the end. */
  next: string | null;
};

/** Whether an avatar can be used. */
export type UserState = "new" | "on" | "off" | "gone";

/** What somebody says they are up to. */
export type UserStatus = {
  /** An emoji, or nothing. */
  emoji: string;
  /** A few words, or nothing. */
  text: string;
  /** When it ends by itself. */
  until: number | null;
};

/** One of the two ways in that an avatar can have. */
export type WayKind = "person" | "mcp";

/** What a change changed. */
export type What = "made" | "contents" | "records" | "place" | "settings" | "access" | "look" | "account" | "trashed" | "restored" | "deleted" | "nothing";

/** When a runner runs. */
export type When = {
  every: number;
} | "changed" | "asked" | "elsewhere" | "always" | "arrives";

/** Who did something: "Sam", "Sam, through Claude" or "Dana, as Sam". */
export type Who = {
  /**
   * What they are called if they have no avatar here, such as the author of
   * something that was brought in.
   */
  name?: string | null | undefined;
  /** Who it really was, if someone acted as this avatar. */
  really: UserName | null;
  /** The AI, script or device they used, if it has a name. */
  through: Through | null;
  /** The avatar. Null when a node did it by itself. */
  user: UserName | null;
};

/**
 * The one error list, the same through every door. A driver's
 * `Error` is written the same way, and has fewer.
 */
export type Wrong = {
  error: "signed_out";
} | {
  error: "cut_off";
} | {
  error: "prove";
} | {
  error: "not_found";
  /** What was looked for. */
  what: string;
} | {
  error: "no_access";
  /** The level that would be enough. */
  needs: Level;
} | {
  error: "bad_input";
  /** Which field is wrong. */
  field: string;
  /** What is wrong with it, written for the person who sent it. */
  why: string;
} | {
  error: "refused";
  /** Why, written for the person who tried. */
  why: string;
} | {
  error: "taken";
  /** The name that is in the way, as it is written there. */
  name: string;
} | {
  /** Its revision now, to look at before trying again. */
  current: number | null;
  error: "conflict";
  /** What changed. */
  what: string;
} | {
  error: "full";
  /** The folder with the quota, or the server. */
  what: string;
} | {
  error: "unsupported";
  /** What was asked for. */
  what: string;
} | {
  error: "unavailable";
  /** What did not answer. */
  what: string;
} | {
  error: "broken";
  /** What went wrong, written for whoever can fix it. */
  why: string;
};

/** Every operation, with what it takes and what it answers. */
export interface Operations {
  /** One node, or something a driver lists in one: what it is, where it is, and what you may do with it. */
  get: {
    input: {
      /** The node. */
      ref: Target;
    };
    answer: Entry;
  };
  /** Everything about using one node: its records, its actions with the input they take, and which of them you may use. Read this before the first call on a kind you do not know. */
  describe: {
    input: {
      /** The node. */
      ref: Target;
    };
    answer: Description;
  };
  /** What is in a node, by name. Something you cannot open is listed without its details. */
  list: {
    input: {
      /** Where the last page ended. */
      after?: string | null | undefined;
      /** How many at most. */
      limit?: number | null | undefined;
      /** The node, or a folder that its driver lists. */
      ref: Target;
    };
    answer: EntryPage;
  };
  /** Every node of one kind or shape that you can open, wherever it is. This is how an app finds what it shows. */
  find: {
    input: {
      /** Where the last page ended. */
      after?: string | null | undefined;
      /** Only this kind. */
      kind?: string | null | undefined;
      /** How many at most. */
      limit?: number | null | undefined;
      /** Only kinds with records of this shape, such as `events`. */
      shape?: string | null | undefined;
      /** Only what is somewhere below this. */
      under?: Target | null | undefined;
    };
    answer: EntryPage;
  };
  /** Nodes, records and comments by their names and their text, best first. Finds only what you can open. */
  search: {
    input: {
      /** Where the last page ended. */
      after?: string | null | undefined;
      /**
       * How far your clock is ahead of UTC, in minutes, for days in the
       * text.
       */
      ahead?: number | null | undefined;
      /** Only what this avatar wrote, sent or made. */
      by?: string | null | undefined;
      /**
       * Only what happened or was written at this time or later, in
       * milliseconds since 1970.
       */
      from?: number | null | undefined;
      /** Only what comes with something: `file`, `link`, `picture`. */
      has?: string | null | undefined;
      /** Only in this kind of node. */
      kind?: string | null | undefined;
      /**
       * Only in these kinds of node, with the comments there. `kind` leaves
       * comments out.
       */
      kinds?: string[] | null | undefined;
      /** How many at most. */
      limit?: number | null | undefined;
      /**
       * The words to look for. Also `"these after one another"`, `-without`,
       * `from:dana`, `has:file`, `is:done`, `in:projects`, `kind:folder`,
       * `before:2026-12-01`, `after:2026-11` and `on:yesterday`.
       */
      text: string;
      /**
       * Only what happened or was written before this time, in milliseconds
       * since 1970.
       */
      to?: number | null | undefined;
      /** Only what is somewhere below this. */
      under?: Target | null | undefined;
    };
    answer: Hits;
  };
  /** Names that fit what was typed so far, best first, with what you use often before the rest. For a link, a path, or choosing somebody. */
  suggest: {
    input: {
      /** Only this kind of node. */
      kind?: string | null | undefined;
      /** Only one of these kinds of node. */
      kinds?: string[] | null | undefined;
      /** How many at most. Left out, 8. */
      limit?: number | null | undefined;
      /**
       * What was typed so far. Empty gives where you were last, the latest
       * first, and `projects/ap` what is in a folder with that name.
       */
      text: string;
      /** Only what is somewhere below this. */
      under?: Target | null | undefined;
      /** What to suggest. Left out, everything. */
      what?: Suggested | null | undefined;
    };
    answer: Suggestion[];
  };
  /** What points at a node: text that mentions it, records with a field that leads there, and links. Only what you can open. */
  backlinks: {
    input: {
      /** Where the last page ended. */
      after?: string | null | undefined;
      /** How many at most. */
      limit?: number | null | undefined;
      /** The node, or something in it. */
      ref: Target;
    };
    answer: BacklinkPage;
  };
  /** Every kind of node there is, with its records and actions. */
  kinds: {
    input: { [none: string]: never };
    answer: Manifest[];
  };
  /** Makes a node. Send bytes, text or a blob to make a file that has them. */
  create: {
    input: {
      /** Its contents, if they were uploaded before. */
      blob?: string | null | undefined;
      /**
       * When it was last changed, if it comes from somewhere else and is older
       * than today. Its history still says who brought it here and when.
       */
      dated?: number | null | undefined;
      /**
       * An ID for it, if a device made it without a connection and other
       * things there point at it already. A random one, as long as a UUID.
       * Refused if it is in use.
       */
      id?: NodeId | null | undefined;
      /** The folder to make it in. */
      in: Target;
      /** What the kind asks for. */
      input?: { [name: string]: unknown } | undefined;
      /** Its kind. Left out, the ending of the name decides. */
      kind?: string | null | undefined;
      /** Its name. */
      name: string;
      /** If the name is taken, use a free one, such as `plan 2.md`. */
      rename?: boolean | undefined;
      /** Its contents, if they are short text. */
      text?: string | null | undefined;
    };
    answer: Made;
  };
  /** Shows a node in a second place. The node itself still decides who can open it. */
  link: {
    input: {
      /** The day it has in lists, if what it leads to is older than today. */
      dated?: number | null | undefined;
      /** The folder to put the link in. */
      in: Target;
      /** Its name. Left out, the name of what it leads to. */
      name?: string | null | undefined;
      /** If the name is taken, use a free one. */
      rename?: boolean | undefined;
      /** The node to lead to. You need Read there. */
      to: Target;
    };
    answer: Entry;
  };
  /** Moves or renames a node, with everything in it. Refs to it keep working. */
  move: {
    input: {
      /** Refuse if the node is not at this revision any more. */
      base?: number | null | undefined;
      /** Its new name. */
      name?: string | null | undefined;
      /** The node. */
      ref: Target;
      /** If the name is taken, use a free one. */
      rename?: boolean | undefined;
      /** The folder to move it to. You need Write there. */
      to?: Target | null | undefined;
    };
    answer: Entry;
  };
  /** Gives a node a color, and an emoji or a small picture in front of its name. Everybody who sees the node sees it that way. What is left out stays. */
  customize: {
    input: {
      /**
       * Its color. One with a saturation of 0 takes it away. How light it is, is up
       * to whoever shows it.
       */
      color?: Shade | null | undefined;
      /** One emoji, in place of a picture. An empty text takes it away. */
      emoji?: string | null | undefined;
      /**
       * A picture, as an uploaded blob, in place of an emoji: PNG, JPEG, WebP or GIF
       * of at most 256 KB, and best a square. An empty text takes it away.
       */
      picture?: string | null | undefined;
      /** The node. For a link, the link itself. */
      ref: Target;
    };
    answer: Entry;
  };
  /** Puts a node in the trash, with everything in it. */
  trash: {
    input: {
      /**
       * Refuse if the node is not at this revision any more, so that nobody
       * throws away what they have not seen.
       */
      base?: number | null | undefined;
      /** The node. */
      ref: Target;
    };
    answer: Done;
  };
  /** What is in the trash and yours to put back, newest first. */
  list_trash: {
    input: {
      /** Where the last page ended. */
      after?: string | null | undefined;
      /** Only these kinds. */
      kinds?: string[] | null | undefined;
      /** How many at most. */
      limit?: number | null | undefined;
      /** Only what was somewhere below this. */
      under?: Target | null | undefined;
    };
    answer: EntryPage;
  };
  /** Takes a node out of the trash, back to where it was. */
  restore: {
    input: {
      /** The node. */
      ref: Target;
      /** Another folder to put it in, for when the old one is gone. */
      to?: Target | null | undefined;
    };
    answer: Entry;
  };
  /** Removes something in the trash for good, with everything in it and all of its history. This cannot be undone. */
  delete: {
    input: {
      /** The node. It has to be in the trash. */
      ref: Target;
    };
    answer: Done;
  };
  /** The settings of a node. */
  get_settings: {
    input: {
      /** The node. */
      ref: Target;
    };
    answer: Settings;
  };
  /** Changes what a node's driver uses as its settings. */
  set_settings: {
    input: {
      /** Refuse if the node is not at this revision any more. */
      base?: number | null | undefined;
      /** The new settings, all of them. */
      own: unknown;
      /** The node. */
      ref: Target;
    };
    answer: Settings;
  };
  /** Limits how much can be in a folder. An avatar's quota is the one on their folder. */
  set_quota: {
    input: {
      /** The most it may take up, or null for no limit. */
      bytes?: number | null | undefined;
      /** The folder. */
      ref: Target;
    };
    answer: Settings;
  };
  /** Says which servers in private networks the drivers of this organization may connect to, such as one at home. They reach the public internet without this. A new one asks for proof that it is you. */
  allow_servers: {
    input: {
      /**
       * All of them, as names or addresses, with a port if only one service
       * is meant: `nas.home.arpa`, `192.168.1.10:993`.
       */
      servers: string[];
    };
    answer: Settings;
  };
  /** How the backups of this organization are doing, and where they go. */
  get_backups: {
    input: { [none: string]: never };
    answer: Backups;
  };
  /** Makes backups at a place from now on, and the first one right away. It signs in there before it answers, so an error says what is wrong with it. The same place again changes how it is reached. Asks for proof that it is you, because a copy of everything goes there. All of it is encrypted before it leaves. */
  add_backup: {
    input: {
      /** How many minutes there are between two backups. 60 if left out. */
      every?: number | null | undefined;
      /**
       * The folder. On the computer that runs the server it is the whole path. For a
       * bucket it is its name, and perhaps a folder in it: `harbor/backup`.
       */
      folder: string;
      /** For SFTP, a private key in place of a password: all of its file. */
      key?: Hidden | null | undefined;
      /**
       * The secret key or the password. Nobody can read it again. Left out for a
       * place that is there already, it stays the same.
       */
      password?: Hidden | null | undefined;
      /** The password of that private key, if it has one. */
      phrase?: Hidden | null | undefined;
      /** The region of a bucket. Usually it is found by itself. */
      region?: string | null | undefined;
      /**
       * The server, with a port if it has another one than usual:
       * `https://s3.example.org`, `nas.home:22`. For a bucket at Amazon, leave it out
       * and say the region.
       */
      server?: string | null | undefined;
      /**
       * The key that the SFTP server has to show, as `SHA256:…`. Left out, it is the
       * one that it showed the first time. With an empty text, a new one is taken.
       */
      server_key?: string | null | undefined;
      /** The access key of a bucket, or the name to sign in with. */
      user?: string | null | undefined;
      /** What kind of place it is. */
      way: BackupWay;
    };
    answer: Backups;
  };
  /** Makes no more backups at a place. What is there stays. Within an hour, `add_backup` still knows its password. Asks for proof that it is you. */
  remove_backup: {
    input: {
      /** Where it is, as `get_backups` says it. */
      path: string;
    };
    answer: Backups;
  };
  /** Makes a backup now, in the background. `get_backups` says when it is done. */
  backup_now: {
    input: { [none: string]: never };
    answer: Done;
  };
  /** Keeps a password or key that a node uses for another server. Nobody can read it again, and neither can the node's driver. */
  set_secret: {
    input: {
      /** Which one, by the field that asks for it. */
      name: string;
      /** The node. */
      ref: Target;
      /** The secret, or null to forget it. */
      secret?: Hidden | null | undefined;
    };
    answer: Done;
  };
  /** The contents of a node. Also of a record, as the file it would be on disk, and of something its driver lists. */
  read: {
    input: {
      /**
       * Another format to have it in, by the ending of a file. `md` is text with
       * headings and lists, whatever the file is, and the best one to read for
       * an AI. An error says so if there is none.
       */
      as?: string | null | undefined;
      /**
       * A blob that the record or node mentions, such as an attachment, in
       * place of the thing itself. The hash alone gives nothing.
       */
      blob?: string | null | undefined;
      /** The first byte to send. */
      from?: number | null | undefined;
      /** What to read. */
      ref: Target;
      /** An earlier revision: of the node, or of the records in it. */
      rev?: number | null | undefined;
      /** The byte to stop before. */
      to?: number | null | undefined;
    };
    answer: Contents;
  };
  /** Replaces the contents of a node, or of a record as the file it is on disk. Send bytes, text or a blob. Every earlier version is kept. A record that is not there yet is made from the file, with the ID in the ref. */
  write: {
    input: {
      /**
       * Refuse if the contents changed after this revision. Without it, the
       * last one to write wins.
       */
      base?: number | null | undefined;
      /**
       * The new contents, if they were uploaded before or are an older version
       * of this.
       */
      blob?: string | null | undefined;
      /** What to write. */
      ref: Target;
      /** The new contents, if they are short text. */
      text?: string | null | undefined;
    };
    answer: Entry;
  };
  /** Stores bytes, to be mentioned in something that follows: a file field, an action, a new node. Bytes that nothing mentions are cleaned up. */
  upload: {
    input: {
      /** What people see when they ask what takes up the space. */
      label?: string | null | undefined;
    };
    answer: StoredBlob;
  };
  /** Stores one part of something large, so that a cut connection does not start it over. Send the parts in order. Without bytes, this only says how much is there. Once all of it is, and the hash is right, it can be used like something that was uploaded in one go. Parts are kept for a week. */
  upload_part: {
    input: {
      /** How big the whole is. */
      bytes: number;
      /** The SHA-256 of the whole, in lowercase hex. */
      hash: string;
      /** What people see when they ask what takes up the space. */
      label?: string | null | undefined;
      /**
       * How many bytes come before this part. If that is not how many are
       * there, nothing is stored.
       */
      start?: number | undefined;
    };
    answer: Uploaded;
  };
  /** One record. */
  get_record: {
    input: {
      /** The record, such as `node:k29x#event/ev1`. */
      ref: Target;
    };
    answer: Found;
  };
  /** Records in a node, filtered and sorted. */
  query: {
    input: {
      /** Which ones. */
      query: Query;
      /** The node. */
      ref: Target;
    };
    answer: NodeRecords;
  };
  /** Records that changed after a revision, earliest change first, each once as it is now. A device that keeps a copy reads this to catch up, and to get all of them the first time. */
  record_changes: {
    input: {
      /** The revision you have. With 0 you get every record there is. */
      after: number;
      /**
       * About how many. A page never ends in the middle of a revision, so it
       * can have more.
       */
      limit?: number | null | undefined;
      /** The node. */
      ref: Target;
    };
    answer: ChangedRecords;
  };
  /** Counts records, for each value of a field or all together, and adds up other fields. */
  tally: {
    input: {
      /** The field to count each value of. Left out, all together. */
      by?: string | null | undefined;
      /** Which ones. Sorting and the limit do not matter. */
      query: Query;
      /** The node. */
      ref: Target;
      /** Fields to add up. */
      sums?: string[] | undefined;
    };
    answer: Tally[];
  };
  /** Uses an action of a node. Which ones there are is in `describe`. */
  call: {
    input: {
      /** The action. */
      action: string;
      /**
       * Refuse if anything in the node changed after this revision. An action
       * that lets the node act for you needs it, so that you turn on what you
       * have seen. There it is only about what the node goes by.
       */
      base?: number | null | undefined;
      /** What the action asks for. */
      input?: { [name: string]: unknown } | undefined;
      /** The ID of the record to use it on, if it works on records. */
      on?: string | null | undefined;
      /** The node, or something its driver lists. */
      ref: Target;
    };
    answer: Called;
  };
  /** Uses several actions of a node in one step: all of them, or none. It is one change in history, and one to take back. Each action finds what the ones before it did. For scripts, imports and AIs. */
  call_all: {
    input: {
      /** Refuse if anything in the node changed after this revision. */
      base?: number | null | undefined;
      /** What to do, in this order. At most 1000. */
      calls: OneCall[];
      /** The node. */
      ref: Target;
    };
    answer: CalledAll;
  };
  /** Saves changes to records that were made on a device, perhaps a while ago. They are merged field by field, and the later value stays. Records that are yours alone, such as how far you have read, need no more than Read. */
  merge: {
    input: {
      /**
       * When they were made by the clock of the device, in milliseconds since
       * 1970.
       */
      at?: number | null | undefined;
      /** The revision the device had when it made them. */
      base: number;
      /** The changes, in order. */
      changes: Change[];
      /**
       * Later revisions that this same device made, from the answers it got
       * since. Whatever else changed after `base` is news to it. Left out,
       * everything you did yourself counts as known.
       */
      mine?: number[] | null | undefined;
      /** The node. */
      ref: Target;
    };
    answer: Merged;
  };
  /** Whether a node works, and the numbers its driver knows. */
  get_status: {
    input: {
      /** The node. */
      ref: Target;
    };
    answer: Status;
  };
  /** Looks into a file that another service gave somebody, such as Google, Notion, Slack or Trello, and says what is in it, what would be made of it and what would be left out. Makes nothing yet. A large file is still being read when this answers. Then ask `imports` how far it is. If Google gave several, put all of them in one folder and give any of them. */
  read_export: {
    input: {
      /** The file. */
      ref: Target;
    };
    answer: Import;
  };
  /** The files from other services that you looked into or brought in, newest first, with how far each one is and what was left out. */
  imports: {
    input: {
      /** Only this one. */
      id?: string | null | undefined;
    };
    answer: Import[];
  };
  /** Makes what `read_export` said, in a folder. Also goes on with one that was stopped, and nothing is made twice. To take all of it back, put what is in `made` in the trash. */
  run_import: {
    input: {
      /**
       * Also bring in what was closed to others there, such as private
       * conversations. It goes into a closed folder in your own folder, never
       * where others can read it.
       */
      closed?: boolean | undefined;
      /** The ID of the import, from `read_export`. */
      id: string;
      /**
       * What to call it there. Left out, the name in the answer to
       * `read_export`.
       */
      name?: string | null | undefined;
      /** The folder to put it in. You need Write there. Not needed to go on. */
      to?: Target | null | undefined;
      /** The IDs of parts to leave out. */
      without?: string[] | undefined;
    };
    answer: Import;
  };
  /** Stops an import. What was made so far stays, and `run_import` goes on. */
  stop_import: {
    input: {
      /** The ID of the import. */
      id: string;
    };
    answer: Import;
  };
  /** Who can open a node, what they may do, and where that comes from. */
  get_access: {
    input: {
      /** The node. */
      ref: Target;
    };
    answer: Access;
  };
  /** Gives an avatar access to a node and to everything in it, or changes what they were given there. This cannot take away what they have from above. */
  share: {
    input: {
      /** What they may do. */
      level: Level;
      /** Only this folder. Folders in it stay closed. */
      only_here?: boolean | undefined;
      /** The node. */
      ref: Target;
      /** When it ends by itself, in milliseconds since 1970. */
      until?: number | null | undefined;
      /** The avatar. */
      user: string;
    };
    answer: Access;
  };
  /** Takes back what an avatar was given at a node. */
  unshare: {
    input: {
      /** The node. */
      ref: Target;
      /** The avatar. */
      user: string;
    };
    answer: Access;
  };
  /** Limits a folder to its own list of people. Only Admins still come in from above. Everybody else there sees its name and nothing more. */
  limit: {
    input: {
      /** Whether it is limited. */
      on: boolean;
      /** The folder. */
      ref: Target;
    };
    answer: Access;
  };
  /** Makes a link that shows a node, and what is in it, to anybody who has the link. They need no avatar, and can look and download. A folder in it with a list of its own stays closed. The answer has the secret part of the link, once: `/open/` and the key. */
  make_link: {
    input: {
      /**
       * A name to recognize it by. Admins of anything in the node read it. Left
       * out, "A link".
       */
      name?: string | null | undefined;
      /** The node. */
      ref: Target;
      /** When it ends by itself, in milliseconds since 1970. Left out, never. */
      until?: number | null | undefined;
    };
    answer: Connected;
  };
  /** Ends a link, whoever made it. Which ones there are is in `get_access`. */
  end_link: {
    input: {
      /** The ID of the link. */
      id: string;
      /** The node it leads to. */
      ref: Target;
    };
    answer: Done;
  };
  /** Asks the Admins of something for access to it. However often this is used, they get one notice. */
  ask_access: {
    input: {
      /** The level you need. Left out, Read. */
      level?: Level | null | undefined;
      /** A few words to go with it. */
      message?: string | undefined;
      /** What you would like to open. */
      ref: Target;
    };
    answer: Done;
  };
  /** Says no to someone who asked for access. To say yes, share it with them. */
  refuse_access: {
    input: {
      /** The node. */
      ref: Target;
      /** Who asked. */
      user: string;
    };
    answer: Access;
  };
  /** Everything that was shared with you and is not in a folder you can open. */
  shared: {
    input: {
      /** Where the last page ended. */
      after?: string | null | undefined;
      /** How many at most. */
      limit?: number | null | undefined;
    };
    answer: EntryPage;
  };
  /** What an avatar was given, one line for each place, with what they may do there. Whatever is in it goes with it, apart from folders with a list of people of their own. Only places that you can open too. An avatar can always open its own folder, and that is not in here. */
  given: {
    input: {
      /** Where the last page ended. */
      after?: string | null | undefined;
      /** How many at most. */
      limit?: number | null | undefined;
      /** The avatar. Left out, you. */
      user?: string | null | undefined;
    };
    answer: GivenPage;
  };
  /** Who you are here, and what you are connected through. */
  me: {
    input: { [none: string]: never };
    answer: Me;
  };
  /** Everybody in the organization, by name. */
  avatars: {
    input: {
      /** Where the last page ended. */
      after?: string | null | undefined;
      /** Also those that were removed, for the names in history. */
      gone?: boolean | undefined;
      /** How many at most. */
      limit?: number | null | undefined;
      /** Only names with this in them. */
      text?: string | null | undefined;
    };
    answer: UserPage;
  };
  /** Adds an avatar, with a folder of its own and nothing else. It needs a way in next: an invitation for a person, or an AI that connects to it over MCP. Until a person signs in to it, whoever made it looks after it. */
  add_avatar: {
    input: {
      /**
       * The name of its folder, which a person also signs in with. Left out, it
       * is made from the name.
       */
      handle?: string | null | undefined;
      /** What people call it. */
      name: string;
    };
    answer: User;
  };
  /** Changes the name, picture or time zone of an avatar. What is left out stays. */
  set_avatar: {
    input: {
      /** The name of its folder. */
      handle?: string | null | undefined;
      /** What people call it. */
      name?: string | null | undefined;
      /**
       * A picture, as an uploaded blob: PNG, JPEG, WebP or GIF. An empty text
       * takes it away. Everybody here can read it, as the `blob` of the avatar.
       */
      picture?: string | null | undefined;
      /** The avatar. Left out, you. */
      user?: string | null | undefined;
      /**
       * The time zone for what happens while they are away, such as
       * `Europe/Berlin`. An empty text lets it follow the device they used
       * last, as it does until one is chosen. Only a person can set it.
       */
      zone?: string | null | undefined;
    };
    answer: User;
  };
  /** Says what you are up to, for everybody here to see: a few words, an emoji, or both. With nothing, it is gone. */
  set_status: {
    input: {
      /** One emoji. */
      emoji?: string | undefined;
      /** A few words, such as `On a boat`. */
      text?: string | undefined;
      /** When it ends by itself, in milliseconds since 1970. */
      until?: number | null | undefined;
    };
    answer: User;
  };
  /** Makes a link that lets a person in to an avatar, for the first time or because they lost every way in. It replaces an earlier link. If somebody signs in to it already, this needs Admin on the whole organization, because the link opens everything they have. Asks for proof that it is you. */
  invite: {
    input: {
      /** How many days it works. Left out, 7. */
      days?: number | null | undefined;
      /** The avatar. */
      user: string;
    };
    answer: Invitation;
  };
  /** Turns an avatar off or back on. Nothing it has is lost. */
  turn_avatar: {
    input: {
      /** Whether it can be used. */
      on: boolean;
      /** The avatar. */
      user: string;
    };
    answer: User;
  };
  /** Removes an avatar and gives what it has to another one. Its folder arrives as "From Sam", and where it was Admin the other one is. Every way in to it and everything shared with it end at once. History keeps the name. `undo` brings it back. */
  remove_avatar: {
    input: {
      /** Only say what would happen. */
      preview?: boolean | undefined;
      /** Who gets what it has. */
      to: string;
      /** Who to remove. */
      user: string;
    };
    answer: Removal;
  };
  /** The browsers, devices, keys and the one MCP connection that act as an avatar. */
  connections: {
    input: {
      /** The avatar. Left out, you. */
      user?: string | null | undefined;
    };
    answer: Connection[];
  };
  /** Connects something to an avatar: an AI over MCP, or a key for a script or another program. The answer has its key, once. An avatar has one MCP connection, so the one before is cut off. Asks for proof that it is you. */
  connect: {
    input: {
      /** What it is. */
      kind: ConnectionKind;
      /**
       * The most a key may do. Left out, everything the avatar can. MCP always
       * can. For less, make another avatar.
       */
      level?: Level | null | undefined;
      /** A name to recognize it by. */
      name: string;
      /**
       * The folders a key may use, with everything in them. Left out,
       * everything the avatar can reach.
       */
      only?: Target[] | null | undefined;
      /** When it ends by itself, in milliseconds since 1970. */
      until?: number | null | undefined;
      /** The avatar. Left out, you. */
      user?: string | null | undefined;
    };
    answer: Connected;
  };
  /** Takes a way in off an avatar: what a person signs in with, or MCP. It ends, or it goes to another avatar that you look after and that has none of that kind. Everything that was signed in or connected that way is out at once. Asks for proof that it is you. */
  take_way_in: {
    input: {
      /** The avatar that gets it. Left out, nobody does. */
      to?: string | null | undefined;
      /** The avatar. Left out, you. */
      user?: string | null | undefined;
      /** Which one. */
      way: WayKind;
    };
    answer: User;
  };
  /** Adds an SSH key to an avatar, with what it may use. Whoever has the private half of it gets in over SSH. From then on it is one of the connections. Asks for proof that it is you. */
  add_ssh_key: {
    input: {
      /** The most it may do. Left out, Write. */
      level?: Level | null | undefined;
      /**
       * A name to recognize it by. Left out, what is written at the end of the
       * key.
       */
      name?: string | null | undefined;
      /**
       * The folders it may use, with everything in them. Left out,
       * everything the avatar can reach.
       */
      only?: Target[] | null | undefined;
      /** The public half: the one line in `id_ed25519.pub`. */
      public_key: string;
      /** When it ends by itself, in milliseconds since 1970. */
      until?: number | null | undefined;
      /** The avatar. Left out, you. */
      user?: string | null | undefined;
    };
    answer: Connection;
  };
  /** Changes a connection, cuts it off, or lets it back in. What is left out stays. Letting it back in or changing what it may do asks for proof that it is you. Cutting it off does not. */
  set_connection: {
    input: {
      /** Its ID. */
      id: string;
      /** The most a key may do. */
      level?: Level | null | undefined;
      /** Its new name. */
      name?: string | null | undefined;
      /** Whether it works. */
      on?: boolean | null | undefined;
      /**
       * The folders a key may use, with everything in them. `/` is everything
       * the avatar can reach.
       */
      only?: Target[] | null | undefined;
    };
    answer: Connection;
  };
  /** Everything that was changed in one node or record, newest first. */
  history: {
    input: {
      /** Where the last page ended. */
      after?: string | null | undefined;
      /** How many at most. */
      limit?: number | null | undefined;
      /** The node, or a record in it. */
      ref: Target;
    };
    answer: HappenedPage;
  };
  /** Takes changes back. What somebody else changed afterwards stays, and is listed. */
  undo: {
    input: {
      /** The changes, by number. */
      changes?: number[] | undefined;
      /** Only say what would happen. */
      preview?: boolean | undefined;
      /**
       * Everything these requests of yours changed, by the ID they were sent
       * with. This works before an answer has arrived.
       */
      requests?: string[] | undefined;
    };
    answer: Undone;
  };
  /** Takes back everything an avatar or one of its connections did since a moment. What somebody else changed afterwards stays, and is listed. */
  undo_since: {
    input: {
      /** Only say what would happen. */
      preview?: boolean | undefined;
      /** The moment, in milliseconds since 1970. */
      since: number;
      /** Only through this connection. */
      through?: string | null | undefined;
      /** Only what is somewhere below this. */
      under?: Target | null | undefined;
      /** The avatar. Left out, you. */
      user?: string | null | undefined;
    };
    answer: Undone;
  };
  /** What happened lately in everything you can open, newest first. */
  activity: {
    input: {
      /** Where the last page ended. */
      after?: string | null | undefined;
      /** How many at most. */
      limit?: number | null | undefined;
      /** Only through this connection. */
      through?: string | null | undefined;
      /** Only what is somewhere below this. */
      under?: Target | null | undefined;
      /** Only what this avatar did. */
      user?: string | null | undefined;
    };
    answer: HappenedPage;
  };
  /** Who opened something in a folder, newest first. */
  opened: {
    input: {
      /** Where the last page ended. */
      after?: string | null | undefined;
      /** How many at most. */
      limit?: number | null | undefined;
      /** The folder or node. */
      ref: Target;
      /** Only this avatar. */
      user?: string | null | undefined;
    };
    answer: OpenedPage;
  };
  /** What an avatar or one of its connections opened, newest first. */
  opened_by: {
    input: {
      /** Where the last page ended. */
      after?: string | null | undefined;
      /** How many at most. */
      limit?: number | null | undefined;
      /** Only since this moment, in milliseconds since 1970. */
      since?: number | null | undefined;
      /** Only through this connection. */
      through?: string | null | undefined;
      /** The avatar. Left out, you. */
      user?: string | null | undefined;
    };
    answer: OpenedPage;
  };
  /** In which folders an avatar or one of their connections opened things, and how often. Each folder counts with everything in it, most used first. */
  opened_in: {
    input: {
      /** Only since this moment, in milliseconds since 1970. */
      since?: number | null | undefined;
      /** Only through this connection. */
      through?: string | null | undefined;
      /** The avatar. Left out, you. */
      user?: string | null | undefined;
    };
    answer: OpenedIn[];
  };
  /** What a node takes up, by label and by what is in it. */
  get_usage: {
    input: {
      /** The node. */
      ref: Target;
    };
    answer: Usage;
  };
  /** Every change to anything you can open, oldest first, and what it was done to as it is now. A device that was away reads this to catch up. */
  changes: {
    input: {
      /**
       * The number of the last change you know. Left out, you get no changes
       * and only learn the number of the last one there is.
       */
      after?: number | null | undefined;
      /** How many at most. */
      limit?: number | null | undefined;
      /**
       * What `mark` was in the answer that had this number. With it the server
       * can tell whether it still has the same past as you.
       */
      seen?: string | null | undefined;
    };
    answer: CaughtUp;
  };
  /** What people wrote about a node, a record, or something its driver lists, oldest first. For a node, also about everything in it, except about other nodes. */
  comments: {
    input: {
      /** Where the last page ended. */
      after?: string | null | undefined;
      /** How many at most. */
      limit?: number | null | undefined;
      /**
       * The node, or something in it. Or one conversation, as in
       * `node:k29x#_talk/t1`.
       */
      ref: Target;
      /** Also conversations that were marked as done. */
      resolved?: boolean | undefined;
    };
    answer: ThreadPage;
  };
  /** Writes a comment, or a reply. Whoever is mentioned gets a notice, if they can open the node. The answer names those who cannot. */
  comment: {
    input: {
      /**
       * Where in the contents it is about. In a text, `{"quote": "the words"}`
       * or `{"line": 12}` or `{"from": 120, "to": 134}`, and it keeps its place
       * when the text changes. Positions count like in JavaScript, with one
       * for the end of a line. With `quote`, `from` says near where, if the
       * words are there several times, and `line` can have a `to_line`.
       * Anything else, such as a point in a picture, is kept as it is.
       */
      place?: unknown | undefined;
      /** The node, or something in it. */
      ref: Target;
      /** The revision of the contents that `place` is in. Left out, the newest. */
      rev?: number | null | undefined;
      /** The text. A link to an avatar in it mentions them: `@Dana`. */
      text: string;
      /** The conversation to reply in. Left out, this starts one. */
      thread?: string | null | undefined;
    };
    answer: Thread;
  };
  /** Changes something you wrote, or removes it. Admins can remove what others wrote. A conversation is gone with the last thing that was said in it. */
  set_comment: {
    input: {
      /** The ID of the remark. */
      id: string;
      /** The node, or something in it. */
      ref: Target;
      /** The new text, or null to remove it. */
      text?: string | null | undefined;
    };
    answer: Done;
  };
  /** Puts an emoji on a comment, or takes yours away again. */
  react: {
    input: {
      /** One emoji. */
      emoji: string;
      /** The ID of the remark. */
      id: string;
      /** Whether it is there. */
      on: boolean;
      /** The node, or something in it. */
      ref: Target;
    };
    answer: Thread;
  };
  /** Marks a conversation as done, or opens it again. */
  resolve: {
    input: {
      /** Whether it is done. */
      on: boolean;
      /** The node, or something in it. */
      ref: Target;
      /** The conversation. */
      thread: string;
    };
    answer: Thread;
  };
  /** What you should know: who shared something with you, mentioned you, or wants access. Newest first. */
  notices: {
    input: {
      /** Where the last page ended. */
      after?: string | null | undefined;
      /**
       * Only those with one of these as their `kind`, for an app that is about
       * one thing.
       */
      kinds?: string[] | null | undefined;
      /** How many at most. */
      limit?: number | null | undefined;
      /** Only the ones you have not seen. */
      unseen?: boolean | undefined;
    };
    answer: NoticePage;
  };
  /** Marks notices as seen. */
  see_notices: {
    input: {
      /** Which ones. Left out, all of them. */
      ids?: string[] | null | undefined;
      /**
       * Only those with one of these as their `kind`. All others stay as they
       * are.
       */
      kinds?: string[] | null | undefined;
    };
    answer: Done;
  };
  /** The file that came with a notice, as text. You may read it even if you cannot open what the notice is about. */
  read_notice: {
    input: {
      /** The notice. */
      id: string;
    };
    answer: Contents;
  };
  /** What you are told about: your quiet hours, and the nodes you silenced. */
  get_notice_settings: {
    input: { [none: string]: never };
    answer: NoticeSettings;
  };
  /** Sets when your devices stay quiet. Notices still arrive, and say that they should make no sound. Others see that you are quiet now, and not when you will be. This sets both, so send the one that is to stay as well. */
  set_quiet: {
    input: {
      /** Every week at these times, in your time zone, or null for none. */
      hours?: QuietHours[] | null | undefined;
      /** Quiet from now until this time, in milliseconds since 1970. */
      until?: number | null | undefined;
    };
    answer: NoticeSettings;
  };
  /** Chooses what you are told about a node and everything in it. */
  silence: {
    input: {
      /** The node. */
      ref: Target;
      /** What still gets through. Null goes back to what applies above. */
      tell?: Tell | null | undefined;
    };
    answer: NoticeSettings;
  };
  /** What you chose for yourself, by name, the same on every device you use. Nobody else can see it. Also what holds here for whoever chose nothing. */
  get_choices: {
    input: { [none: string]: never };
    answer: Choices;
  };
  /** Chooses something for yourself. Every name is a choice of its own, and the ones you leave out stay as they are. */
  set_choices: {
    input: {
      /**
       * How long ago you chose this, in milliseconds, if it had to wait for a
       * connection. What was chosen after that on another device stays.
       */
      ago?: number | null | undefined;
      /**
       * The new values, by name. Null takes a choice back. A name is made of
       * lowercase letters, digits and `-_./`, such as `open/json`.
       *
       * Colors are `colors/accent` and `colors/surface`, each as
       * `{"hue": 250, "saturation": 60}` with a hue up to 360 and a saturation
       * up to 100, `colors/contrast` as `true` for pure black or white, and
       * `colors/brightness` as `"light"` or `"dark"`. Without one it is as on
       * the device.
       *
       * What is pinned in the sidebar is `pins/` and the ID of a node, as in
       * `pins/k29x`, with a number. Lower ones come first.
       */
      values: { [name: string]: unknown };
    };
    answer: Choices;
  };
  /** Chooses for everybody here who has not chosen for themselves. What people chose stays, and whoever takes that back gets this. */
  set_defaults: {
    input: {
      /**
       * The new values, by name, as in `set_choices`. Null takes one back. Only
       * `colors/accent` and `colors/surface` can have one, and `files/direct`.
       * If that is false, devices in the same network do not pass files to each
       * other, whatever somebody chose on theirs.
       */
      values: { [name: string]: unknown };
    };
    answer: Choices;
  };
  /** Who is looking at a node right now. */
  here: {
    input: {
      /** The node. */
      ref: Target;
    };
    answer: Present[];
  };
  /** Says that you are looking at a node, and where in it. Say it again when the place changes, and at least once a minute. */
  arrive: {
    input: {
      /** Where in it you are. */
      place?: unknown | undefined;
      /** The node. */
      ref: Target;
      /** A name for this screen, because you can have several. */
      screen: string;
    };
    answer: Present[];
  };
  /** Says that you stopped looking. */
  leave: {
    input: {
      /** The node. */
      ref: Target;
      /** The name of the screen. */
      screen: string;
    };
    answer: Done;
  };
  /** Remembers that you were at a node just now. `suggest` with nothing typed lists where you were, the latest first, and after that what you only read. Say it when a person has the node in front of them. Nobody else can see it. */
  visit: {
    input: {
      /** The node. */
      ref: Target;
    };
    answer: Done;
  };
  /** Sends a message to everybody who is watching a node. It is not kept. */
  signal: {
    input: {
      /** Which message, from the manifest. */
      message: string;
      /** The node. */
      ref: Target;
      /** What it says. */
      values?: { [name: string]: unknown } | undefined;
    };
    answer: Done;
  };
  /** Every call that goes on right now in something you can open. */
  calls: {
    input: { [none: string]: never };
    answer: CallNow[];
  };
  /** Joins the call at a node, or starts one. Sound and pictures go from browser to browser, and this is how they learn of each other. Say it again every few seconds with the `id` of the call, or you are out of it. */
  join_call: {
    input: {
      /** Who started the call you are in, by ID. */
      by?: NodeId | null | undefined;
      /** Whether others can see you. */
      camera?: boolean | undefined;
      /** The call you are in already. Left out, whichever goes on there now. */
      id?: string | null | undefined;
      /** The node. */
      ref: Target;
      /**
       * A name for this screen. You are in a call with one at a time, and the
       * last one you joined with counts.
       */
      screen: string;
      /** Whether others can see your screen. */
      sharing?: boolean | undefined;
      /**
       * When the call you are in started, in milliseconds since 1970. With this
       * and `by` a call goes on after the server was started again.
       */
      since?: number | null | undefined;
      /** Whether others can hear you. */
      sound?: boolean | undefined;
    };
    answer: Joined;
  };
  /** Leaves a call. If you are not in it, this says that you will not come, and your devices stop ringing. */
  leave_call: {
    input: {
      /** The node. */
      ref: Target;
      /** The name of the screen. Left out, whichever you are in it with. */
      screen?: string | null | undefined;
    };
    answer: Done;
  };
  /** Tells one screen in a call something, such as how to reach you. Nobody else hears it, and it is not kept. It arrives as the message `call`, with the name of your screen in `from`. */
  signal_call: {
    input: {
      /** The node. */
      ref: Target;
      /** The name of your screen. */
      screen: string;
      /** The name of theirs. */
      to: string;
      /** What it says. */
      values?: { [name: string]: unknown } | undefined;
    };
    answer: Done;
  };
  /** For a device that keeps folders in step. Says where it is in its own networks, so that it and others there can pass each other what is in files, and it does not have to come through this server every time. Say it again twice a minute, or you are not there any more. */
  meet: {
    input: {
      /**
       * Its addresses in private networks, each with how much of it is the
       * network, such as `192.168.1.20/24`. With none, it is not there.
       */
      at: string[];
      /** The public half of the key it has for this, as 64 letters and digits. */
      key: string;
      /** The port it listens on there. Left out while it does not. */
      port?: number | null | undefined;
    };
    answer: Met;
  };
  /** Which devices in the same network may have what is in a file, with a permit for each. Only for a device that said where it is with `meet`. */
  near: {
    input: {
      /**
       * The hash of what you look for. If something else is in the file by now,
       * nobody has it.
       */
      hash: string;
      /** The file. */
      ref: Target;
    };
    answer: Nearby;
  };
  /** The hashes of the pieces of a file, to check what another device gives you. A large file is still being read, so ask again as long as there are more. */
  piece_hashes: {
    input: {
      /** How many you know already. */
      after?: number | undefined;
      /** The hash of all of it. */
      hash: string;
      /** The file. */
      ref: Target;
    };
    answer: PieceList;
  };
  /** For a device that others ask for something: whether each of them may have it at this very moment. Ask this several times a second for as long as something is on its way, and stop when the answers stop. */
  may_give: {
    input: {
      /** What they showed. */
      permits: Shown[];
    };
    answer: Allowed;
  };
  /** Makes a code that lets a program join and stand for a node, such as the one on a computer: `nbk worker join <address> <code>`. It works once and for fifteen minutes. If another program stood for the node, that one is out as soon as the new one is in. */
  join_code: {
    input: {
      /** The node. */
      ref: Target;
    };
    answer: CodeToJoin;
  };
  /** The programs that stand for nodes you can open, and whether each is there right now. Where you have Write, also who is using it for what. */
  programs: {
    input: {
      /** Only this one. */
      ref?: Target | null | undefined;
    };
    answer: Program[];
  };
  /** Forgets the program that stands for a node, and hangs up on it. It has to join again with a new code. */
  cut_off: {
    input: {
      /** The node. */
      ref: Target;
    };
    answer: Done;
  };
  /** Who used the program of a node and for what, newest first. Also what goes on right now. This is for whoever may use it, and not for everybody who sees that it is there. */
  uses: {
    input: {
      /** Where the last page ended. */
      after?: string | null | undefined;
      /** How many at most. */
      limit?: number | null | undefined;
      /** The node. */
      ref: Target;
    };
    answer: UseOfPage;
  };
  /** Ends something that somebody is doing with a program, such as a terminal that is still open. Whoever does it can always end it themselves. */
  end_use: {
    input: {
      /** Which use, from `programs`. */
      id: string;
      /** The node. */
      ref: Target;
    };
    answer: Done;
  };
  /** Runs something on a computer: whichever has the tags, has room, and lets you. It is tried again if you say so, and never runs twice at once. The job belongs to the node: whoever can open that sees it, with all it prints. */
  start_job: {
    input: {
      /**
       * A program and what it gets, in place of a script. With neither, the image
       * does what it does by itself.
       */
      args?: string[] | undefined;
      /** Only on this computer. */
      computer?: Target | null | undefined;
      /** How many cores it needs. Left out, one. */
      cores?: number | null | undefined;
      /** What it finds in its environment. Whoever sees the job can read this. */
      env?: { [name: string]: string } | undefined;
      /** Files for it. It finds them where it starts. */
      files?: FileForJob[] | undefined;
      /**
       * The image of a container, such as `alpine:3`. Without one it runs on the
       * computer itself, which few computers allow.
       */
      image?: string | null | undefined;
      /**
       * The folder for them. They go in a new one in it. Left out, the node, if it
       * is a folder.
       */
      into?: Target | null | undefined;
      /**
       * Which files it leaves to keep, by their paths, such as `dist/app.zip` or
       * `dist`.
       */
      keep?: string[] | undefined;
      /** After how many seconds it is ended. Left out, an hour. */
      limit?: number | null | undefined;
      /** How much memory it needs, in bytes. */
      memory?: number | null | undefined;
      /**
       * The node it belongs to, such as a folder. At a computer, it runs on that
       * one.
       */
      ref: Target;
      /** A script for the shell. It stops at the first thing that fails. */
      run?: string | null | undefined;
      /**
       * The same for what nobody may see. It is encrypted here, taken out of what
       * the job prints, and gone once the job is over. Whoever owns the computer
       * that runs it could see it.
       */
      secrets?: { [name: string]: Hidden } | undefined;
      /**
       * Only on computers that have all of these. Every computer has `linux`,
       * `macos` or `windows`, `x64` or `arm64`, and `containers` if it can.
       */
      tags?: string[] | undefined;
      /** What to call it. Left out, the beginning of what it runs. */
      title?: string | null | undefined;
      /** How often it is tried, all in all. Left out, once. */
      tries?: number | null | undefined;
      /**
       * How many seconds to wait before the second try. After that it is twice as
       * long each time. Left out, ten.
       */
      wait?: number | null | undefined;
    };
    answer: Job;
  };
  /** Jobs, newest first: all that you can see, or those of one node. */
  jobs: {
    input: {
      /** Where the last page ended. */
      after?: string | null | undefined;
      /** Only what ran on this computer. */
      computer?: Target | null | undefined;
      /** How many at most. */
      limit?: number | null | undefined;
      /** Only what belongs to this node. */
      ref?: Target | null | undefined;
      /** Only what is waiting, running, done, failed or stopped. */
      state?: JobState | null | undefined;
    };
    answer: JobPage;
  };
  /** One job. */
  get_job: {
    input: {
      /** The job. */
      id: string;
    };
    answer: Job;
  };
  /** What a job printed, bit by bit, also while it runs. Colors stay, and everything else that a terminal would obey is taken out. */
  job_output: {
    input: {
      /** Where the last piece ended. Left out, from the start. */
      after?: number | null | undefined;
      /** The job. */
      id: string;
      /** Only about the last so many bytes, if there is no `after`. */
      last?: number | null | undefined;
      /** Leaves out the colors as well. */
      plain?: boolean | undefined;
      /** Which try. Left out, the last one. */
      turn?: number | null | undefined;
      /**
       * If there is nothing new yet, how many seconds to wait for something, 25 at
       * most.
       */
      wait?: number | null | undefined;
    };
    answer: Printed;
  };
  /** Stops a job. If it runs, it gets five seconds to end by itself. */
  stop_job: {
    input: {
      /** The job. */
      id: string;
    };
    answer: Job;
  };
  /** Runs a job that is over once more, as a new one and as you. Not one with secrets, because those are gone. */
  run_job_again: {
    input: {
      /** The job. */
      id: string;
    };
    answer: Job;
  };
  /** Runs a command on a computer, and gives back what it printed once it is over. This is for something short. A job is for what takes long, or has to be tried again. It counts as a terminal: the computer decides whether you get one. */
  run_command: {
    input: {
      /** What it reads. */
      input?: string | null | undefined;
      /** The computer. */
      ref: Target;
      /** What to run, for the shell there. */
      run: string;
      /** After how many seconds it is ended, 600 at most. Left out, 60. */
      seconds?: number | null | undefined;
    };
    answer: Ran;
  };
  /** The terminals that you have open on a computer, also those you do not look at right now. `end_use` ends one. */
  terminals: {
    input: {
      /** The computer. */
      ref: Target;
    };
    answer: OpenTerminal[];
  };
  /** Takes a picture of the screen of a computer. Whoever sits there sees that somebody looks. Over MCP you get to see it. */
  see_screen: {
    input: {
      /** The computer. */
      ref: Target;
      /** Which screen, if there are several. Left out, 0, which is the first. */
      screen?: number | undefined;
    };
    answer: ScreenShot;
  };
  /** Uses the mouse and the keyboard of a computer, and takes a picture of what came of it. Whoever sits there sees that somebody does, and can end it. */
  use_screen: {
    input: {
      /**
       * What to do, one after the other. Places are dots of the picture that
       * `see_screen` gives.
       */
      acts: ScreenAct[];
      /** The computer. */
      ref: Target;
      /** Which screen, if there are several. Left out, 0, which is the first. */
      screen?: number | undefined;
    };
    answer: ScreenShot;
  };
  /** Copies files and folders, with everything in them: from a computer into the tree, from the tree to a computer, or anywhere else you may write. It goes on by itself, and `copies` says how far it is. A name that is taken gets a number. */
  copy: {
    input: {
      /** What to copy. You need Read there, and Write for what is on a computer. */
      from: Target[];
      /** The folder to copy it to. You need Write there. */
      to: Target;
    };
    answer: Copying;
  };
  /** What you are copying from this device, and what you copied in the last hour. */
  copies: {
    input: { [none: string]: never };
    answer: Copying[];
  };
  /** Stops copying. What was copied already stays. */
  stop_copy: {
    input: {
      /** Its ID. */
      id: string;
    };
    answer: Done;
  };
  /** Tells you when something changes, as it happens. */
  watch: {
    input: {
      /**
       * The number of the last change you know, to hear about later ones
       * first.
       */
      after?: number | null | undefined;
      /**
       * What to watch, each with everything in it. Left out, everything you
       * can open. Who is there and messages come only for nodes named here.
       */
      on?: Target[] | undefined;
    };
    answer: Event;
  };
}

export type OpId = keyof Operations;
export type Input<O extends OpId> = Operations[O]['input'];
export type Answer<O extends OpId> = Operations[O]['answer'];

/** Whether each one only looks, and what travels next to it. */
export const OPERATIONS = {
  get: { does: 'looks', body: 'none' },
  describe: { does: 'looks', body: 'none' },
  list: { does: 'looks', body: 'none' },
  find: { does: 'looks', body: 'none' },
  search: { does: 'looks', body: 'none' },
  suggest: { does: 'looks', body: 'none' },
  backlinks: { does: 'looks', body: 'none' },
  kinds: { does: 'looks', body: 'none' },
  create: { does: 'changes', body: 'bytes_in' },
  link: { does: 'changes', body: 'none' },
  move: { does: 'changes', body: 'none' },
  customize: { does: 'changes', body: 'none' },
  trash: { does: 'changes', body: 'none' },
  list_trash: { does: 'looks', body: 'none' },
  restore: { does: 'changes', body: 'none' },
  delete: { does: 'changes', body: 'none' },
  get_settings: { does: 'looks', body: 'none' },
  set_settings: { does: 'changes', body: 'none' },
  set_quota: { does: 'changes', body: 'none' },
  allow_servers: { does: 'changes', body: 'none' },
  get_backups: { does: 'looks', body: 'none' },
  add_backup: { does: 'changes', body: 'none' },
  remove_backup: { does: 'changes', body: 'none' },
  backup_now: { does: 'changes', body: 'none' },
  set_secret: { does: 'changes', body: 'none' },
  read: { does: 'looks', body: 'bytes_out' },
  write: { does: 'changes', body: 'bytes_in' },
  upload: { does: 'changes', body: 'bytes_in' },
  upload_part: { does: 'changes', body: 'bytes_in' },
  get_record: { does: 'looks', body: 'none' },
  query: { does: 'looks', body: 'none' },
  record_changes: { does: 'looks', body: 'none' },
  tally: { does: 'looks', body: 'none' },
  call: { does: 'changes', body: 'none' },
  call_all: { does: 'changes', body: 'none' },
  merge: { does: 'changes', body: 'none' },
  get_status: { does: 'looks', body: 'none' },
  read_export: { does: 'changes', body: 'none' },
  imports: { does: 'looks', body: 'none' },
  run_import: { does: 'changes', body: 'none' },
  stop_import: { does: 'changes', body: 'none' },
  get_access: { does: 'looks', body: 'none' },
  share: { does: 'changes', body: 'none' },
  unshare: { does: 'changes', body: 'none' },
  limit: { does: 'changes', body: 'none' },
  make_link: { does: 'changes', body: 'none' },
  end_link: { does: 'changes', body: 'none' },
  ask_access: { does: 'changes', body: 'none' },
  refuse_access: { does: 'changes', body: 'none' },
  shared: { does: 'looks', body: 'none' },
  given: { does: 'looks', body: 'none' },
  me: { does: 'looks', body: 'none' },
  avatars: { does: 'looks', body: 'none' },
  add_avatar: { does: 'changes', body: 'none' },
  set_avatar: { does: 'changes', body: 'none' },
  set_status: { does: 'changes', body: 'none' },
  invite: { does: 'changes', body: 'none' },
  turn_avatar: { does: 'changes', body: 'none' },
  remove_avatar: { does: 'changes', body: 'none' },
  connections: { does: 'looks', body: 'none' },
  connect: { does: 'changes', body: 'none' },
  take_way_in: { does: 'changes', body: 'none' },
  add_ssh_key: { does: 'changes', body: 'none' },
  set_connection: { does: 'changes', body: 'none' },
  history: { does: 'looks', body: 'none' },
  undo: { does: 'changes', body: 'none' },
  undo_since: { does: 'changes', body: 'none' },
  activity: { does: 'looks', body: 'none' },
  opened: { does: 'looks', body: 'none' },
  opened_by: { does: 'looks', body: 'none' },
  opened_in: { does: 'looks', body: 'none' },
  get_usage: { does: 'looks', body: 'none' },
  changes: { does: 'looks', body: 'none' },
  comments: { does: 'looks', body: 'none' },
  comment: { does: 'changes', body: 'none' },
  set_comment: { does: 'changes', body: 'none' },
  react: { does: 'changes', body: 'none' },
  resolve: { does: 'changes', body: 'none' },
  notices: { does: 'looks', body: 'none' },
  see_notices: { does: 'changes', body: 'none' },
  read_notice: { does: 'looks', body: 'none' },
  get_notice_settings: { does: 'looks', body: 'none' },
  set_quiet: { does: 'changes', body: 'none' },
  silence: { does: 'changes', body: 'none' },
  get_choices: { does: 'looks', body: 'none' },
  set_choices: { does: 'changes', body: 'none' },
  set_defaults: { does: 'changes', body: 'none' },
  here: { does: 'looks', body: 'none' },
  arrive: { does: 'changes', body: 'none' },
  leave: { does: 'changes', body: 'none' },
  visit: { does: 'changes', body: 'none' },
  signal: { does: 'changes', body: 'none' },
  calls: { does: 'looks', body: 'none' },
  join_call: { does: 'changes', body: 'none' },
  leave_call: { does: 'changes', body: 'none' },
  signal_call: { does: 'changes', body: 'none' },
  meet: { does: 'changes', body: 'none' },
  near: { does: 'looks', body: 'none' },
  piece_hashes: { does: 'looks', body: 'none' },
  may_give: { does: 'looks', body: 'none' },
  join_code: { does: 'changes', body: 'none' },
  programs: { does: 'looks', body: 'none' },
  cut_off: { does: 'changes', body: 'none' },
  uses: { does: 'looks', body: 'none' },
  end_use: { does: 'changes', body: 'none' },
  start_job: { does: 'changes', body: 'none' },
  jobs: { does: 'looks', body: 'none' },
  get_job: { does: 'looks', body: 'none' },
  job_output: { does: 'looks', body: 'none' },
  stop_job: { does: 'changes', body: 'none' },
  run_job_again: { does: 'changes', body: 'none' },
  run_command: { does: 'changes', body: 'none' },
  terminals: { does: 'looks', body: 'none' },
  see_screen: { does: 'looks', body: 'none' },
  use_screen: { does: 'changes', body: 'none' },
  copy: { does: 'changes', body: 'none' },
  copies: { does: 'looks', body: 'none' },
  stop_copy: { does: 'changes', body: 'none' },
  watch: { does: 'looks', body: 'events' },
} as const satisfies { [O in OpId]: { does: 'looks' | 'changes'; body: 'none' | 'bytes_in' | 'bytes_out' | 'events' } };
