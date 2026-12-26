# What we use from others

Every library that ships in the program or its apps, and why it is there. node.black is AGPL-3.0, so each one needs a license that fits. Tools that only run while building are listed at the end.

Add a line in the pull request that adds the library. Before adding one, ask whether a small piece of our own would do.

## Rust

| Library | License | For |
| --- | --- | --- |
| [aes-kw](https://github.com/RustCrypto/key-wraps) | MIT or Apache-2.0 | The names of encrypted files on disk |
| [arboard](https://github.com/1Password/arboard) | MIT or Apache-2.0. On Windows it brings [clipboard-win](https://github.com/DoumanAsh/clipboard-win), BSL-1.0 | The clipboard of a computer whose screen somebody uses |
| [async-trait](https://github.com/dtolnay/async-trait) | MIT or Apache-2.0 | Async functions in the driver contract |
| [axum](https://github.com/tokio-rs/axum), [hyper](https://hyper.rs), [tower-http](https://github.com/tower-rs/tower-http) and the small ones around them: `bytes`, `futures-util`, `http-body-util`, `hyper-util`, `tokio-util` | MIT, or MIT or Apache-2.0 | HTTP in both directions, WebSockets, and compressing answers |
| [base64](https://github.com/marshallpierce/rust-base64) | MIT or Apache-2.0 | Files and passwords in mail, pictures inside a page and for an AI, the names and keys of Git and calendar apps, and SSH keys |
| [chacha20poly1305](https://github.com/RustCrypto/AEADs) | MIT or Apache-2.0 | Encrypting secrets |
| [base64](https://github.com/marshallpierce/rust-base64) | MIT or Apache-2.0 | Files and passwords in mail, pictures inside a page and for an AI, and the names and keys of Git and calendar apps |
| [base64](https://github.com/marshallpierce/rust-base64) | MIT or Apache-2.0 | Files and passwords in mail, pictures inside a page and for an AI, the shape of a pointer, and the names and keys of Git and calendar apps |
| [cap-std](https://github.com/bytecodealliance/cap-std), with cap-fs-ext | MIT or Apache-2.0 | Opening a file on a computer from the folder it is in, and never through a link |
| [chacha20poly1305](https://github.com/RustCrypto/AEADs) | MIT or Apache-2.0 | Encrypting secrets and backups |
| [chardetng](https://github.com/hsivonen/chardetng) | MIT or Apache-2.0 | Guessing the encoding of a text |
| [clap](https://github.com/clap-rs/clap), with clap_complete | MIT or Apache-2.0 | Reading what somebody typed after `nbk`, and completing it in a shell |
| [crossterm](https://github.com/crossterm-rs/crossterm) | MIT | Every key as it is, and the size of the window, for `nbk shell` |
| [emojis](https://github.com/rossmacarthur/emojis), with names from Unicode inside | MIT or Apache-2.0, and Unicode-3.0 | What `:tada:` means in an export of Slack |
| [enigo](https://github.com/enigo-rs/enigo) | MIT | The mouse and the keyboard of a Mac and of Windows, for the screen of a computer |
| [encoding_rs](https://github.com/hsivonen/encoding_rs) | MIT or Apache-2.0, and BSD-3-Clause | Text in other encodings than UTF-8 |
| [flate2](https://github.com/rust-lang/flate2-rs) | MIT or Apache-2.0 | Unpacking what `git` compresses on its way to us, zip and office files, packing the ones in the demo, and making backups smaller |
| [font8x8](https://github.com/saibatizoku/font8x8-rs) | MIT, the letters are in the public domain | The words in the bar on a Linux screen, where no font has to be installed |
| [getrandom](https://github.com/rust-random/getrandom) | MIT or Apache-2.0 | Random IDs and keys, from the operating system |
| [gitoxide](https://github.com/GitoxideLabs/gitoxide): `gix-hash`, `gix-object`, `gix-odb`, `gix-ref`, `gix-validate` | MIT or Apache-2.0 | Reading Git repositories |
| [hkdf](https://github.com/RustCrypto/KDFs), [hmac](https://github.com/RustCrypto/MACs) | MIT or Apache-2.0 | Making other keys from the one of the organization, naming the pieces of a backup, and signing for a server that wants proof and not the secret |
| [hkdf](https://github.com/RustCrypto/KDFs), [hmac](https://github.com/RustCrypto/MACs) | MIT or Apache-2.0 | Making other keys from the one of the organization, naming the pieces of a backup, and proving to another name server that both know a key |
| [hickory-dns](https://github.com/hickory-dns/hickory-dns): `hickory-proto` and `hickory-resolver` | MIT or Apache-2.0 | Reading and writing the messages of name servers, and asking them. The name server itself is ours |
| [hkdf](https://github.com/RustCrypto/KDFs), [hmac](https://github.com/RustCrypto/MACs) | MIT or Apache-2.0 | Making other keys from the one of the organization, naming the pieces of a backup, and the codes of authenticator apps |
| [html5ever](https://github.com/servo/html5ever) | MIT or Apache-2.0 | Reading HTML the way browsers do |
| [if-addrs](https://github.com/messense/if-addrs) | MIT or BSD-3-Clause | The addresses of this computer, to say where a phone finds the server, and other computers in the same network |
| [image](https://github.com/image-rs/image) | MIT or Apache-2.0 | Small copies of pictures. We do not write our own picture decoders. |
| [imagesize](https://github.com/Roughsketch/imagesize) | MIT | How large a picture is, without unpacking it |
| [imara-diff](https://github.com/pascalkuthe/imara-diff) | Apache-2.0 | Comparing files line by line |
| [jiff](https://github.com/BurntSushi/jiff), with the [time zone database](https://www.iana.org/time-zones) inside | MIT or Unlicense, public domain | Dates, times and time zones |
| [jpeg-encoder](https://github.com/vstroebel/jpeg-encoder) | MIT or Apache-2.0, and IJG | The photographs in the demo, and films on the screen of a computer until they stand still. It is all Rust, and uses no codec of the system |
| [kamadak-exif](https://github.com/kamadak/exif-rs) | BSD-2-Clause | When, where and with what a photo was taken |
| [keyring](https://github.com/open-source-cooperative/keyring-rs) | MIT or Apache-2.0 | Keeps the key of a desktop app in the system's keychain |
| [landlock](https://github.com/landlock-lsm/rust-landlock) | MIT or Apache-2.0 | Keeping commands that run on a computer away from its key, on Linux |
| [lofty](https://github.com/Serial-ATA/lofty-rs) | MIT or Apache-2.0 | The title, the length and the cover of a song |
| [heic](https://github.com/imazen/heic), with `heic-core` and the small libraries of its makers for vector instructions | AGPL-3.0, those MIT or Apache-2.0 | Unpacking photos of iPhones. We take it under the AGPL. A commercial license exists as well. |
| [memchr](https://github.com/BurntSushi/memchr), [regex](https://github.com/rust-lang/regex) | MIT or Unlicense, MIT or Apache-2.0 | Finding words in logs |
| [miniz_oxide](https://github.com/Frommi/miniz_oxide), [crc32fast](https://github.com/srijs/rust-crc32fast) | MIT, Zlib or Apache-2.0, MIT or Apache-2.0 | Reading a part of what is packed |
| [mail-parser](https://github.com/stalwartlabs/mail-parser) | MIT or Apache-2.0 | Reading mail |
| [mail-auth](https://github.com/stalwartlabs/mail-auth) | MIT or Apache-2.0 | Checking who sent a mail, and signing our own (SPF, DKIM, DMARC). Brings `mail-builder`, `gethostname` and `lru-cache` along, and [similar](https://github.com/mitsuhiko/similar), which is Apache-2.0 |
| [rcgen](https://github.com/rustls/rcgen) | MIT or Apache-2.0 | The certificate that the mail server makes for itself, and those for tests |
| [nix](https://github.com/nix-rust/nix) | MIT | Measuring the memory of the process that reads files, on macOS |
| [png](https://github.com/image-rs/image-png) | MIT or Apache-2.0 | What is on the screen of a computer, without loss. It is all Rust as well |
| [portable-pty](https://github.com/wezterm/wezterm/tree/main/pty) | MIT. It brings [serial2](https://github.com/de-vri-es/serial2-rs), BSD-2-Clause or Apache-2.0 | A terminal for a shell, on every system |
| [pulldown-cmark](https://github.com/pulldown-cmark/pulldown-cmark) | MIT | Markdown as HTML, in mail we send, finding mentions in a message, links, tags and boxes to tick in a note, and links in what comes from another service |
| [qrcodegen](https://github.com/nayuki/QR-Code-generator) | MIT | Pictures that a phone reads with its camera, for signing in |
| [quick-xml](https://github.com/tafia/quick-xml) | MIT | The XML inside office files |
| [roxmltree](https://github.com/RazrFalcon/roxmltree) | MIT or Apache-2.0 | Reading what calendar apps send over CalDAV, and what S3 and WebDAV servers answer |
| [rquickjs](https://github.com/DelSkayn/rquickjs), with [QuickJS-ng](https://github.com/quickjs-ng/quickjs) inside | MIT | Trying a small app on the server, in the process that can open nothing |
| [roxmltree](https://github.com/RazrFalcon/roxmltree) | MIT or Apache-2.0 | Reading what calendar apps send over CalDAV |
| [roxmltree](https://github.com/RazrFalcon/roxmltree) | MIT or Apache-2.0 | Reading what calendar apps send over CalDAV, and XML files with settings. Also in the browser |
| [reqwest](https://github.com/seanmonstar/reqwest) | MIT or Apache-2.0 | HTTP from a device to its server, and fetching what an AI program says about itself |
| [notify](https://github.com/notify-rs/notify) | CC0-1.0 | Hearing from the system that something changed in a synced folder, in the desktop app |
| [rusqlite](https://github.com/rusqlite/rusqlite), with SQLite inside | MIT, public domain | All databases |
| [russh](https://github.com/warp-tech/russh), with aws-lc | Apache-2.0, and as below | Being an SSH server |
| [rustix](https://github.com/bytecodealliance/rustix) | MIT or Apache-2.0 | Limits on the process that reads files, how many files the server may open, stopping a program, the pipes a push is decided through, and letting two files change places in one step |
| [russh](https://github.com/Eugeny/russh), with [ssh-key](https://github.com/RustCrypto/SSH) and [curve25519-dalek](https://github.com/dalek-cryptography/curve25519-dalek) inside | Apache-2.0, MIT or Apache-2.0, BSD-3-Clause | Signing in at another server over SSH |
| [rustls](https://github.com/rustls/rustls), with [aws-lc](https://github.com/aws/aws-lc-rs) inside and the certificates of [webpki-roots](https://github.com/rustls/webpki-roots) | MIT, Apache-2.0 or ISC. aws-lc also BSD-3-Clause, the certificates CDLA-Permissive-2.0 | TLS from a device to its server, the same on every system, and from there to others |
| [tokio-rustls](https://github.com/rustls/tokio-rustls), [rustls-native-certs](https://github.com/rustls/rustls-native-certs) | MIT or Apache-2.0, and ISC | TLS to other servers, with the authorities the computer trusts |
| [schemars](https://github.com/GREsau/schemars) | MIT | Describing our types as JSON Schema, for MCP and the generated client |
| [saphyr-parser](https://github.com/saphyr-rs/saphyr), with [arraydeque](https://github.com/andylokandy/arraydeque) | MIT or Apache-2.0 | Where each value in a YAML file stands. Also in the browser |
| [serde](https://serde.rs), [serde_json](https://github.com/serde-rs/json), [serde_path_to_error](https://github.com/dtolnay/path-to-error) | MIT or Apache-2.0 | Data in and out |
| [sha1, sha2](https://github.com/RustCrypto/hashes) | MIT or Apache-2.0 | Naming blobs |
| [notify-rust](https://github.com/hoodie/notify-rust), [tauri-winrt-notification](https://github.com/tauri-apps/winrt-notification) | MIT or Apache-2.0 | Notices on Linux and on Windows |
| [objc2](https://github.com/madsmtm/objc2) with `block2` and Apple's frameworks | MIT, or Zlib, Apache-2.0 or MIT | Notices, the menu in Finder and the window of the tray on a Mac. Tauri brings most of it already. |
| [Tauri](https://tauri.app), with its plugins for autostart, dialog, haptics, opener and single-instance | MIT or Apache-2.0 | The desktop and phone apps. It brings about 480 crates. All are permissive except five under MPL-2.0, which fits as well. |
| [snow](https://github.com/mcginty/snow) | MIT or Apache-2.0 | The encrypted line between a computer and its server, or two computers in one network, and who is who on it |
| [sysinfo](https://github.com/GuillaumeGomez/sysinfo) | MIT | What a computer is: its system, its name and its memory |
| [tempfile](https://github.com/Stebalien/tempfile) | MIT or Apache-2.0 | Folders and files that remove themselves, and uploads on their way in |
| [thiserror](https://github.com/dtolnay/thiserror) | MIT or Apache-2.0 | Error types |
| [tokio](https://tokio.rs) | MIT | Waiting for many things at once |
| [tokio-tungstenite](https://github.com/snapview/tokio-tungstenite) | MIT | The connection that stays open, in the apps and in devices |
| [turn-server-proto](https://github.com/ystreet/turn-proto), with stun-proto, stun-types and turn-types | MIT or Apache-2.0 | The protocol of the relay for calls, which browsers call TURN. The sockets are ours. |
| [tokio-tungstenite](https://github.com/snapview/tokio-tungstenite) | MIT | The connection that stays open, in the apps, in devices and on computers |
| [toml](https://github.com/toml-rs/toml), with `toml_parser` and [winnow](https://github.com/winnow-rs/winnow) | MIT or Apache-2.0, winnow MIT | The settings file of a computer, and where each value in a TOML file stands. The last two also in the browser |
| [trash](https://github.com/Byron/trash-rs) | MIT | The trash of a computer, on every system |
| [toml](https://github.com/toml-rs/toml) | MIT or Apache-2.0 | The settings file of a computer |
| [unicode-normalization](https://github.com/unicode-rs/unicode-normalization) | MIT or Apache-2.0, and Unicode-3.0 | Telling when two names are the same |
| [url](https://github.com/servo/rust-url), `percent-encoding` | MIT or Apache-2.0 | Reading and writing addresses |
| [webauthn-rs](https://github.com/kanidm/webauthn-rs), `uuid` | MPL-2.0, MIT or Apache-2.0 | Checking passkeys. No OpenSSL since 0.6. |
| [x11rb](https://github.com/psychon/x11rb) | MIT or Apache-2.0 | The screen, the mouse and the keyboard of a Linux desktop, with nothing but its protocol |
| [xcap](https://github.com/nashaofu/xcap) | Apache-2.0 | Pictures of the screen of a Mac and of Windows. What it needs on Linux is in our lock file and in no build |
| [zeroize](https://github.com/RustCrypto/utils) | MIT or Apache-2.0 | Clearing secrets from memory |

Mail holds what Gmail calls its own labels in 73 languages, from [Got Your Back](https://github.com/GAM-team/got-your-back) (Apache-2.0).

The calendar holds a table from [Unicode's CLDR](https://github.com/unicode-org/cldr) (Unicode-3.0) with what Windows calls each time zone.
## Programs that have to be installed

| Program | License | For |
| --- | --- | --- |
| [Git](https://git-scm.com) 2.41 or newer | GPL-2.0 | Hosting repositories. We start it and do not contain it. |
| [FFmpeg](https://ffmpeg.org), if somebody wants it | LGPL-2.1 or GPL-2.0, as it was built | Copies of films that a browser does not play. Everything else works without it. |

Computers that run workflows get these images when they need them, from whoever makes them. We contain none of them, and an Admin can name others.

| Image | License | For |
| --- | --- | --- |
| [catthehacker/ubuntu](https://github.com/catthehacker/docker_images) | MIT, with the licenses of what is in it | What `ubuntu-latest` stands for |
| [alpine](https://hub.docker.com/_/alpine), [node](https://hub.docker.com/_/node) | MIT, with the licenses of what is in them | The way of a job back to the server, and JavaScript for images that have none |
| [actions-runner](https://github.com/actions/runner) | MIT | `nbk worker github` |

## Web

| Library | License | For |
| --- | --- | --- |
| [acorn](https://github.com/acornjs/acorn), [acorn-jsx](https://github.com/acornjs/acorn-jsx) | MIT | Reading the file of a small app |
| [docx-editor](https://github.com/eigenpal/docx-editor) by EigenPal: `core`, `fonts` and `i18n`, and nothing else from there. `pro`, `editor-api`, `docx-to-pdf` and `telemetry` need a paid license and must not come in, not even as something optional. | Apache-2.0 | Word files on their pages. It loads when one is opened, in a frame. |
| What it brings: `prosemirror-*`, `orderedmap`, `fast-xml-parser` and its small parts, `bidi-js`, `utif2`, `pako`, `harfbuzzjs` with [HarfBuzz](https://harfbuzz.github.io) inside, `emf-converter` | MIT. `pako` also Zlib, `emf-converter` Apache-2.0 | Editing, right-to-left text, old pictures and the shapes of letters |
| Fonts from its package: Carlito, Liberation, Selawik, Noto Sans Arabic, Math and Symbols 2, and Caladea. TeX Gyre is left out. | OFL-1.1, Caladea Apache-2.0 | As wide as the fonts of Word, so that lines and pages break where they do there. Their licenses go along, in `assets/word-frame/licenses`. |
| [fflate](https://github.com/101arrowz/fflate) | MIT | The zip that a Word file is |
| [CodeMirror](https://codemirror.net), with its parsers ([Lezer](https://lezer.codemirror.net)) and languages | MIT | The text editor, and the colors in code |
| [Lucide](https://lucide.dev) | ISC | Icons |
| [age-encryption](https://github.com/FiloSottile/typage), by the author of age | BSD-3-Clause | Giving somebody the key of a vault that is encrypted end to end, in the browser |
| [noble](https://paulmillr.com/noble/): `ciphers`, `curves`, `hashes` and `post-quantum`, with [scure-base](https://github.com/paulmillr/scure-base) | MIT | Encrypting the entries of such a vault. age is built on them too. |
| [xterm.js](https://xtermjs.org), with its addons `fit`, `search`, `unicode11`, `web-links` and `webgl` | MIT | A terminal in the browser |
| [Radix](https://www.radix-ui.com/primitives) | MIT | Focus, menus and dialogs under our components |
| [React](https://react.dev) | MIT | Screens |
| [pdfjs-dist](https://github.com/mozilla/pdf.js) | Apache-2.0. Inside it OpenJPEG (BSD-2), JBIG2 of PDFium (BSD-3), qcms (MIT) and Adobe's tables of letters (BSD-3) | The pages of a PDF on phones |
| [react-reconciler](https://github.com/facebook/react/tree/main/packages/react-reconciler), `scheduler` | MIT | React without a page, for small apps |

## Only while building or testing

| Tool | License |
| --- | --- |
| [base64](https://github.com/marshallpierce/rust-base64), [p256](https://github.com/RustCrypto/elliptic-curves), for a passkey in software, and [tokio-tungstenite](https://github.com/snapview/tokio-tungstenite), as a client in tests | MIT or Apache-2.0, MIT |
| [CommonMark's test suite](https://github.com/commonmark/commonmark-spec), read by a test and not copied here | CC-BY-SA-4.0 |
| Nine Word files from the tests of [Apache POI](https://github.com/apache/poi) and one from [python-docx](https://github.com/python-openxml/python-docx), in `packages/word/test/public` | Apache-2.0, MIT |
| Files with settings of well-known programs, in `crates/nbk-settings/tests/known`, each with where it is from | MIT, Apache-2.0, CC0-1.0, AGPL-3.0 |
| [Playwright](https://playwright.dev) | Apache-2.0 |
| [rmcp](https://github.com/modelcontextprotocol/rust-sdk), the official client library for MCP | Apache-2.0 |
| [TypeScript](https://www.typescriptlang.org) | Apache-2.0 |
| [ureq](https://github.com/algesten/ureq), to talk to the server in tests | MIT or Apache-2.0 |
| [turn-client-proto](https://github.com/ystreet/turn-proto), the other side of the relay in tests | MIT or Apache-2.0 |
| [Vite](https://vite.dev) and its React plugin | MIT |
| [python-dateutil](https://github.com/dateutil/dateutil), only for the results in `drivers/calendar/tests/known` | Apache-2.0 and BSD-3-Clause |
