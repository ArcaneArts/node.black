// What the main app and every app for one job share, and what a driver's
// screens are built from besides the components. See README.md.

export { App, type AppProps } from './app.tsx';
export { type AddressOf, type AppScreen, type AppWeb, driver, type DriverWeb, type FileBody, type FileOffer, type KindOpened, type KindScreen, type KindWeb, type Lazy, type NoticeBody } from './driver.ts';
export { browserTab, type Device, madeUpDevice } from './device.ts';
export { backStill, go, isBehind, replace, type Route, toApp, toPath, toRef, toSearch, useRoute, withQuery } from './route.ts';
export { endingOf, type Kinds, type Links, load, type ShareTo, type Tells, useAddress, useDevice, useEverywhere, useHome, useKinds, useLinks, useMe, useSetup, useSync, useVisit, useWay } from './setup.tsx';
export { addAs, type Added, dayOf, type Shaped, shapeOf, startOf, useShape } from './shapes.ts';
export { KeepHere, Lately, NodeComments, NodeScreen, remarkOf, useAdmins, useOfflineStrip, usePath, useSaid, useTalks, useThreads, WhoHas } from './node-screen.tsx';
export { useChoices } from './find/choices.tsx';
export { ahead } from './find/lines.ts';
export { type FoundAt, placeOf, useFoundAt } from './find/place.ts';
export { partFor, readTyped, type Typed, writeTyped } from './find/typed.ts';
export { download, actsOn, useNodeActs } from './node-acts.tsx';
export { callAction, toField, toInput } from './call-acts.tsx';
export { pickFolder } from './places.tsx';
export { type PathLinks, pathLinks, pathsIn } from './paths.ts';
export { askWhen, soon } from './when.tsx';
export { type Auth, whyNot } from './sign-in/auth.ts';
export { AddApp } from './sign-in/app-code.tsx';
export { type AsksPasskey, proven } from './sign-in/prove.tsx';
export { Start } from './sign-in/start.tsx';
export { Sharing } from './sharing/sharing.tsx';
export { OpenedText } from './open/opened.tsx';
export type { KindEmbed } from './driver.ts';
export { readLines } from './embed/address.ts';
export { EmbedCode, sayLines } from './embed/embed-code.tsx';
export { EmbedText } from './embed/embed-text.tsx';
export { NodeCard, NodeEmbed, type OfNode, useOfNode, Within } from './embed/embed.tsx';
export { plainly, type TextHosts, textHosts } from './text.tsx';
export { headOf, nameFor, titleOf } from './text/names.ts';
export { asFile, type Variable, variablesIn, withName, withNew, without, withValue, wrongName } from './variables.ts';
export { TextPage } from './text/lazy.tsx';
export type { TextPageProps } from './text/text-page.tsx';
export { type FileVersion, versionAt } from './text/versions.ts';
export { useVersions, type Versions } from './text/use-versions.ts';
export type { Drawing, TextKind } from './text/words.tsx';
export { chooseIn, Tree } from './tree/tree.tsx';
