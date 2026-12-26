// Everything a screen is made from. If something you need is not here, it is
// missing: say so, instead of drawing it yourself.
// What each is for is in docs/, one file per group.

// Around the app
export { tryColors, Ui } from './ui.tsx';
export { type Colors, PLAIN, PRESETS, sameShade, type Shade, shadeOf, tintColor, type Worn } from './colors.ts';
export { keep as keepColors, kept as keptColors, wear as wearColors } from './wear.ts';
export type { Host, WritingProps } from './host.tsx';
export { useClock, usePerson, useWords } from './host.tsx';
export { Shell, type Place, type PlaceGroup, type You } from './shell.tsx';
export type { Inside as PlacesInside } from './side.tsx';
export { type OneApp } from './alone.tsx';
export { travel } from './travel.ts';
export { byFinger } from './finger.ts';
export { useWidth, type Width } from './width.ts';

// A screen
export { Beside, type Panel, Screen, Section, Split, type Tab, Tabs, WithFoot } from './screen.tsx';
export type { PathPart, Suggest, Suggested } from './path.tsx';
export { beDiscreet, copySecret, copyText, type Discreet } from './copy.ts';
export { Canvas, Code, Copy, Go, Headline, Mark, Prose, Strong, Text } from './text.tsx';

// Show
export { Browse, type BrowseProps, type Column, type Sort, type Thing } from './browse.tsx';
export { Board, type Card, type Lane } from './board.tsx';
export { Broken, Caught } from './broken.tsx';
export { Embed, EmbedEmpty, EmbedPicture } from './embed.tsx';
export { Printed } from './printed.tsx';
export { Checklist, type Did, Facts, Feed, List, type Row } from './list.tsx';
export { Heading, Keep, Look, type LookAt, Steady, Summary } from './look.tsx';
export { Figure, Largest, type Part, Trend, Used } from './charts.tsx';
export { type Cover, Covered, useUnseen } from './covered.tsx';
export { History, type Version } from './history.tsx';
export { Ago, Count, Face, Faces, type Lead, type Marks, People, Status, SyncMark, Tag } from './marks.tsx';

export { type Pin, Picture, Steps } from './picture.tsx';
export { closeLook, QuickLook, QuickPage } from './quick.tsx';

// Talk
export { Comments, largeShot, type Message, type Remark, type Shot, Shots, type Talk, Thread, type ThreadHandle } from './talk.tsx';
export { Poll, type PollOption } from './poll.tsx';
export { pickSign } from './sign.tsx';
export { Compose, type ComposeHandle, type Offer } from './compose.tsx';
export { CallBar, CallControls, type Caller, CallStage, Ringing } from './call.tsx';
export { Letter, type LetterFile, type LetterHandle, type LetterSize, type LetterText } from './letter.tsx';

// Do
export { type Further, Act, ActMenu, ActRow, type Action, type Acts, acts, type Once, Toolbar, useOffer } from './acts.tsx';
export { closeMenu, openMenu } from './menu.tsx';
export { hasRow, rename } from './naming.tsx';
export { Dialog, show } from './dialog.tsx';
export { DropArea } from './drop.tsx';

// Ask
export { type Setting, Settings, type SettingsProps } from './settings.tsx';
export { type Field, Form, type Holds, type Value, type Values } from './form.tsx';
export { OneOf, type Option, SomeOf, Switch } from './choose.tsx';
export { type Address, Addresses, type Reachable, readAddresses, writeAddress, wrongAddress } from './addresses.tsx';
export { Month, type Pickable, PickOne, PickPerson, PickPlace, PickTime, type PlaceToPick } from './pick.tsx';
export { PickColor } from './color.tsx';
export { Appearance } from './appearance.tsx';
export { type Filter, type FilterOption, Find } from './find.tsx';
export { Found, type FoundLine } from './found.tsx';
export { CommandBar, type Hit, type Inside, openCommandBar } from './command.tsx';

// Tell
export { Front, Loading, NoAccess, NotHere, Nothing, Offline, say, Strip } from './tell.tsx';
export { Codes, Scan } from './scan.tsx';

// Words
export { type Words, count, listed, quoted, size } from './words.ts';
export { type At, type Icon, type Live, type Person, type Stranger, type Sync, type Tint, TINTS, type Tone, type Who } from './types.ts';
