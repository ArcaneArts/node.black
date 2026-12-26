# What we use from others

Every library that ships in the program or its apps, and why it is there. node.black is AGPL-3.0, so each one needs a license that fits. Tools that only run while building are listed at the end.

Add a line in the pull request that adds the library. Before adding one, ask whether a small piece of our own would do.

## Rust

| Library | License | For |
| --- | --- | --- |
| [aes-kw](https://github.com/RustCrypto/key-wraps) | MIT or Apache-2.0 | The names of encrypted files on disk |
| [arboard](https://github.com/1Password/arboard) | MIT or Apache-2.0 | The clipboard of a computer whose screen somebody uses. On Windows it brings [clipboard-win](https://github.com/DoumanAsh/clipboard-win) (BSL-1.0). |
| [async-trait](https://github.com/dtolnay/async-trait) | MIT or Apache-2.0 | Async functions in the driver contract |
| [aws-lc-rs](https://github.com/aws/aws-lc-rs) | ISC and (Apache-2.0 or ISC) | Making keys and signing for a node, and the cryptography behind TLS |
| [axum](https://github.com/tokio-rs/axum) | MIT | Sending requests to the right part of the server and opening WebSockets |
| [hyper](https://hyper.rs) | MIT | HTTP in both directions |
| [tower-http](https://github.com/tower-rs/tower-http) | MIT | Compressing answers and setting HTTP headers |
| [bytes](https://github.com/tokio-rs/bytes) | MIT | Sharing bytes without copying them |
| [futures-util](https://github.com/rust-lang/futures-rs) | MIT or Apache-2.0 | Reading streams and sending messages over WebSockets |
| [http-body](https://github.com/hyperium/http-body) | MIT | The body of an HTTP request or answer |
| [http-body-util](https://github.com/hyperium/http-body) | MIT | Collecting a body or reading it a piece at a time |
| [hyper-util](https://github.com/hyperium/hyper-util) | MIT | Running HTTP connections on Tokio |
| [tokio-util](https://github.com/tokio-rs/tokio) | MIT | Passing data between streams and readers and stopping work |
| [base64](https://github.com/marshallpierce/rust-base64) | MIT or Apache-2.0 | Files and passwords in mail, pictures in pages and for an AI, the shape of a pointer, Git and calendar app names and keys, SSH keys and passkeys in tests |
| [brotli](https://github.com/dropbox/rust-brotli) | BSD-3-Clause and MIT | Compressing the files the server sends to a browser |
| [cap-std](https://github.com/bytecodealliance/cap-std) | Apache-2.0 with LLVM-exception or MIT or Apache-2.0 | Opening files from a folder a computer has shared |
| [cap-fs-ext](https://github.com/bytecodealliance/cap-std) | Apache-2.0 with LLVM-exception or MIT or Apache-2.0 | Keeping those files inside the folder by refusing to follow links |
| [chacha20poly1305](https://github.com/RustCrypto/AEADs) | MIT or Apache-2.0 | Encrypting secrets and backups |
| [chardetng](https://github.com/hsivonen/chardetng) | MIT or Apache-2.0 | Guessing the encoding of a text |
| [clap](https://github.com/clap-rs/clap) | MIT or Apache-2.0 | Reading what somebody typed after `nbk` |
| [clap_complete](https://github.com/clap-rs/clap) | MIT or Apache-2.0 | Completing commands in a shell |
| [crossterm](https://github.com/crossterm-rs/crossterm) | MIT | Every key as it is, and the size of the window, for `nbk shell` |
| [emojis](https://github.com/rossmacarthur/emojis) | (MIT or Apache-2.0) and Unicode-3.0 | What `:tada:` means in an export of Slack |
| [enigo](https://github.com/enigo-rs/enigo) | MIT | The mouse and the keyboard of a Mac and of Windows, for the screen of a computer |
| [encoding_rs](https://github.com/hsivonen/encoding_rs) | (MIT or Apache-2.0) and BSD-3-Clause | Text in other encodings than UTF-8 |
| [flate2](https://github.com/rust-lang/flate2-rs) | MIT or Apache-2.0 | Unpacking what `git` compresses on its way to us, zip and office files, packing the ones in the demo, and making backups smaller |
| [font8x8](https://github.com/saibatizoku/font8x8-rs) | MIT | The words in the bar on a Linux screen, where no font has to be installed. The letters are in the public domain. |
| [getrandom](https://github.com/rust-random/getrandom) | MIT or Apache-2.0 | Random IDs and keys, from the operating system |
| [gix-hash](https://github.com/GitoxideLabs/gitoxide) | MIT or Apache-2.0 | Git object IDs |
| [gix-object](https://github.com/GitoxideLabs/gitoxide) | MIT or Apache-2.0 | Reading commits, trees and tags |
| [gix-odb](https://github.com/GitoxideLabs/gitoxide) | MIT or Apache-2.0 | Finding loose and packed Git objects |
| [gix-ref](https://github.com/GitoxideLabs/gitoxide) | MIT or Apache-2.0 | Reading branches and tags |
| [gix-validate](https://github.com/GitoxideLabs/gitoxide) | MIT or Apache-2.0 | Checking Git names |
| [hickory-proto](https://github.com/hickory-dns/hickory-dns) | MIT or Apache-2.0 | Reading and writing DNS messages for our name server |
| [hickory-resolver](https://github.com/hickory-dns/hickory-dns) | MIT or Apache-2.0 | Asking name servers for addresses and other records |
| [hkdf](https://github.com/RustCrypto/KDFs) | MIT or Apache-2.0 | Making other keys from the key of the organization |
| [hmac](https://github.com/RustCrypto/MACs) | MIT or Apache-2.0 | Naming pieces of a backup, signing requests without sending the secret, proving that two name servers share a key and making authenticator codes |
| [html5ever](https://github.com/servo/html5ever) | MIT or Apache-2.0 | Reading HTML the way browsers do |
| [if-addrs](https://github.com/messense/if-addrs) | MIT or BSD-3-Clause | The addresses of this computer, to say where a phone finds the server, and other computers in the same network |
| [image](https://github.com/image-rs/image) | MIT or Apache-2.0 | Small copies of pictures. We do not write our own picture decoders. |
| [imagesize](https://github.com/Roughsketch/imagesize) | MIT | How large a picture is, without unpacking it |
| [imara-diff](https://github.com/pascalkuthe/imara-diff) | Apache-2.0 | Comparing files line by line |
| [jiff](https://github.com/BurntSushi/jiff) | Unlicense or MIT | Dates, times and time zones |
| [jiff-tzdb](https://github.com/BurntSushi/jiff) | Unlicense or MIT | The version of the public domain time zone database used by the calendar |
| [jni](https://github.com/jni-rs/jni-rs) | MIT or Apache-2.0 | Starting and stopping background work from Android |
| [jpeg-encoder](https://github.com/vstroebel/jpeg-encoder) | (MIT or Apache-2.0) and IJG | The photographs in the demo, and films on the screen of a computer until they stand still. It is all Rust, and uses no codec of the system |
| [kamadak-exif](https://github.com/kamadak/exif-rs) | BSD-2-Clause | When, where and with what a photo was taken |
| [keyring](https://github.com/open-source-cooperative/keyring-rs) | MIT or Apache-2.0 | Keeps the key of a desktop app in the system's keychain |
| [landlock](https://github.com/landlock-lsm/rust-landlock) | MIT or Apache-2.0 | Keeping commands that run on a computer away from its key, on Linux |
| [lofty](https://github.com/Serial-ATA/lofty-rs) | MIT or Apache-2.0 | The title, the length and the cover of a song |
| [heic](https://github.com/imazen/heic) | AGPL-3.0-only or LicenseRef-Imazen-Commercial | Unpacking iPhone photos. We use the AGPL option for this and the `heic-core` library inside it. |
| [memchr](https://github.com/BurntSushi/memchr) | Unlicense or MIT | Finding bytes in logs |
| [regex](https://github.com/rust-lang/regex) | MIT or Apache-2.0 | Finding words and patterns in logs |
| [miniz_oxide](https://github.com/Frommi/miniz_oxide) | MIT or Zlib or Apache-2.0 | Unpacking part of a compressed file |
| [crc32fast](https://github.com/srijs/rust-crc32fast) | MIT or Apache-2.0 | Checking the contents of packed files |
| [mail-parser](https://github.com/stalwartlabs/mail-parser) | MIT or Apache-2.0 | Reading mail |
| [mail-auth](https://github.com/stalwartlabs/mail-auth) | MIT or Apache-2.0 | Checking who sent a mail, and signing our own (SPF, DKIM, DMARC). Brings `mail-builder`, `gethostname` and `lru-cache` along, and [similar](https://github.com/mitsuhiko/similar), which is Apache-2.0 |
| [rcgen](https://github.com/rustls/rcgen) | MIT or Apache-2.0 | The certificate that the mail server makes for itself, and those for tests |
| [nix](https://github.com/nix-rust/nix) | MIT | Measuring the memory of the process that reads files, on macOS |
| [png](https://github.com/image-rs/image-png) | MIT or Apache-2.0 | What is on the screen of a computer, without loss. It is all Rust as well |
| [portable-pty](https://github.com/wezterm/wezterm/tree/main/pty) | MIT | A terminal for a shell, on every system. It brings [serial2](https://github.com/de-vri-es/serial2-rs) (BSD-2-Clause or Apache-2.0). |
| [pulldown-cmark](https://github.com/pulldown-cmark/pulldown-cmark) | MIT | Markdown as HTML, in mail we send, finding mentions in a message, links, tags and boxes to tick in a note, and links in what comes from another service |
| [qrcodegen](https://github.com/nayuki/QR-Code-generator) | MIT | Pictures that a phone reads with its camera, for signing in |
| [quick-xml](https://github.com/tafia/quick-xml) | MIT | The XML inside office files |
| [roxmltree](https://github.com/RazrFalcon/roxmltree) | MIT or Apache-2.0 | Reading what calendar apps send over CalDAV, what S3 and WebDAV servers answer, and XML settings files, including in the browser |
| [rquickjs](https://github.com/DelSkayn/rquickjs), with [QuickJS-ng](https://github.com/quickjs-ng/quickjs) inside | MIT | Trying a small app on the server, in the process that can open nothing |
| [reqwest](https://github.com/seanmonstar/reqwest) | MIT or Apache-2.0 | HTTP from a device to its server, and fetching what an AI program says about itself |
| [notify](https://github.com/notify-rs/notify) | CC0-1.0 | Hearing from the system that something changed in a synced folder, in the desktop app |
| [rusqlite](https://github.com/rusqlite/rusqlite) | MIT | All databases. SQLite is in the public domain. |
| [russh](https://github.com/warp-tech/russh) | Apache-2.0 | Serving Git over SSH and signing in at other servers. It brings `ssh-key` (MIT or Apache-2.0) and `curve25519-dalek` (BSD-3-Clause). |
| [rustix](https://github.com/bytecodealliance/rustix) | Apache-2.0 with LLVM-exception or MIT or Apache-2.0 | Limits on the process that reads files, how many files the server may open, stopping a program, the pipes a push is decided through, and letting two files change places in one step |
| [rustls](https://github.com/rustls/rustls) | Apache-2.0 or ISC or MIT | TLS between devices, our server and other servers. The underlying AWS library also includes BSD-3-Clause code. |
| [webpki-roots](https://github.com/rustls/webpki-roots) | CDLA-Permissive-2.0 | Trusted certificates that go with the apps and server |
| [tokio-rustls](https://github.com/rustls/tokio-rustls) | MIT or Apache-2.0 | TLS on connections that Tokio handles |
| [rustls-native-certs](https://github.com/rustls/rustls-native-certs) | Apache-2.0 or ISC or MIT | Reading the certificates the computer trusts |
| [schemars](https://github.com/GREsau/schemars) | MIT | Describing our types as JSON Schema, for MCP and the generated client |
| [saphyr-parser](https://github.com/saphyr-rs/saphyr), with [arraydeque](https://github.com/andylokandy/arraydeque) | MIT or Apache-2.0 | Where each value in a YAML file stands. Also in the browser |
| [serde](https://serde.rs) | MIT or Apache-2.0 | Turning our data into values other programs can read and back again |
| [serde_json](https://github.com/serde-rs/json) | MIT or Apache-2.0 | Reading and writing JSON |
| [serde_path_to_error](https://github.com/dtolnay/path-to-error) | MIT or Apache-2.0 | Showing which field in the data was wrong |
| [sha1](https://github.com/RustCrypto/hashes) | MIT or Apache-2.0 | Codes for authenticator apps |
| [sha2](https://github.com/RustCrypto/hashes) | MIT or Apache-2.0 | Naming blobs, checking files and making authenticator codes |
| [notify-rust](https://github.com/hoodie/notify-rust) | MIT or Apache-2.0 | Notices on Linux |
| [tauri-winrt-notification](https://github.com/tauri-apps/winrt-notification) | MIT or Apache-2.0 | Notices on Windows |
| [objc2](https://github.com/madsmtm/objc2) | MIT | Calling Apple frameworks from Rust |
| [block2](https://github.com/madsmtm/objc2) | MIT | Passing callbacks to Apple frameworks |
| [objc2-app-kit](https://github.com/madsmtm/objc2) | Zlib or MIT or Apache-2.0 | The Finder menu and the tray window on a Mac |
| [objc2-core-graphics](https://github.com/madsmtm/objc2) | Zlib or MIT or Apache-2.0 | Checking permission to see the screen of a Mac |
| [objc2-foundation](https://github.com/madsmtm/objc2) | MIT | Strings and other values used by Apple frameworks |
| [objc2-user-notifications](https://github.com/madsmtm/objc2) | Zlib or MIT or Apache-2.0 | Notices on a Mac |
| [tauri](https://github.com/tauri-apps/tauri) | MIT or Apache-2.0 | The desktop and phone apps |
| [tauri-plugin-autostart](https://github.com/tauri-apps/plugins-workspace) | MIT or Apache-2.0 | Starting the app at login |
| [tauri-plugin-dialog](https://github.com/tauri-apps/plugins-workspace) | MIT or Apache-2.0 | Asking somebody to pick a file or folder |
| [tauri-plugin-haptics](https://github.com/tauri-apps/plugins-workspace) | MIT or Apache-2.0 | Feedback somebody can feel on a phone |
| [tauri-plugin-opener](https://github.com/tauri-apps/plugins-workspace) | MIT or Apache-2.0 | Opening files and links in other apps |
| [tauri-plugin-single-instance](https://github.com/tauri-apps/plugins-workspace) | MIT or Apache-2.0 | Sending a second launch to the running app |
| [snow](https://github.com/mcginty/snow) | MIT or Apache-2.0 | The encrypted line between a computer and its server, or two computers in one network, and who is who on it |
| [sysinfo](https://github.com/GuillaumeGomez/sysinfo) | MIT | What a computer is: its system, its name and its memory |
| [tempfile](https://github.com/Stebalien/tempfile) | MIT or Apache-2.0 | Folders and files that remove themselves, and uploads on their way in |
| [thiserror](https://github.com/dtolnay/thiserror) | MIT or Apache-2.0 | Error types |
| [tokio](https://tokio.rs) | MIT | Waiting for many things at once |
| [turn-server-proto](https://github.com/ystreet/turn-proto), with stun-proto, stun-types and turn-types | MIT or Apache-2.0 | The protocol of the relay for calls, which browsers call TURN. The sockets are ours. |
| [tokio-tungstenite](https://github.com/snapview/tokio-tungstenite) | MIT | The connection that stays open in apps, on devices and on computers, and a WebSocket client in tests |
| [toml](https://github.com/toml-rs/toml) | MIT or Apache-2.0 | The settings file of a computer |
| [toml_parser](https://github.com/toml-rs/toml) | MIT or Apache-2.0 | Where each value in a TOML file stands, also in the browser. It uses [winnow](https://github.com/winnow-rs/winnow) (MIT). |
| [trash](https://github.com/Byron/trash-rs) | MIT | The trash of a computer, on every system |
| [unicode-normalization](https://github.com/unicode-rs/unicode-normalization) | (MIT or Apache-2.0) and Unicode-3.0 | Telling when two names are the same |
| [url](https://github.com/servo/rust-url) | MIT or Apache-2.0 | Reading and writing addresses |
| [percent-encoding](https://github.com/servo/rust-url/) | MIT or Apache-2.0 | Escaping characters in addresses and reading them back |
| [webauthn-rs](https://github.com/kanidm/webauthn-rs) | MPL-2.0 | Checking passkeys without OpenSSL |
| [uuid](https://github.com/uuid-rs/uuid) | MIT or Apache-2.0 | User IDs for passkeys |
| [windows-sys](https://github.com/microsoft/windows-rs) | MIT or Apache-2.0 | Checking free space on a Windows disk |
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
| [acorn](https://github.com/acornjs/acorn) | MIT | Reading the JavaScript of a small app |
| [acorn-jsx](https://github.com/acornjs/acorn-jsx) | MIT | Reading the JSX in it |
| [@docx-editor.dev/core](https://github.com/eigenpal/docx-editor) by EigenPal, with `i18n` inside. `pro`, `editor-api`, `docx-to-pdf` and `telemetry` need a paid license and must not come in, not even as something optional. | Apache-2.0 | Word files on their pages. It loads when one is opened, in a frame. |
| What it brings: `prosemirror-*`, `orderedmap`, `fast-xml-parser` and its small parts, `bidi-js`, `utif2`, `pako`, `harfbuzzjs` with [HarfBuzz](https://harfbuzz.github.io) inside, `emf-converter` | MIT. `pako` also Zlib, `emf-converter` Apache-2.0 | Editing, right-to-left text, old pictures and the shapes of letters |
| [@docx-editor.dev/fonts](https://github.com/eigenpal/docx-editor) | Apache-2.0 and OFL-1.1 and LicenseRef-GUST-Font-License | Carlito, Liberation, Selawik, Noto Sans Arabic, Math and Symbols 2 (OFL-1.1) and Caladea (Apache-2.0) keep Word line and page breaks. We leave out TeX Gyre under the GUST license. The other licenses go in `assets/word-frame/licenses`. |
| [fflate](https://github.com/101arrowz/fflate) | MIT | The zip that a Word file is |
| [@codemirror/autocomplete](https://www.npmjs.com/package/@codemirror/autocomplete) | MIT | Suggestions while typing |
| [@codemirror/commands](https://www.npmjs.com/package/@codemirror/commands) | MIT | Editing commands and keyboard shortcuts |
| [@codemirror/language](https://www.npmjs.com/package/@codemirror/language) | MIT | Recognizing and coloring code |
| [@codemirror/language-data](https://www.npmjs.com/package/@codemirror/language-data) | MIT | Choosing a language by name or file type |
| [@codemirror/merge](https://www.npmjs.com/package/@codemirror/merge) | MIT | Showing two versions side by side |
| [@codemirror/search](https://www.npmjs.com/package/@codemirror/search) | MIT | Finding and replacing text |
| [@codemirror/state](https://www.npmjs.com/package/@codemirror/state) | MIT | The text, selection and changes in the editor |
| [@codemirror/view](https://www.npmjs.com/package/@codemirror/view) | MIT | Drawing the editor and handling input |
| [@lezer/common](https://www.npmjs.com/package/@lezer/common) | MIT | Reading the structure of code |
| [@lezer/highlight](https://www.npmjs.com/package/@lezer/highlight) | MIT | Choosing colors for parts of the code |
| [@lezer/markdown](https://www.npmjs.com/package/@lezer/markdown) | MIT | Reading Markdown in the editor |
| [lucide-react](https://lucide.dev) | ISC | Icons |
| [age-encryption](https://github.com/FiloSottile/typage), by the author of age | BSD-3-Clause | Giving somebody the key of a vault that is encrypted end to end, in the browser. It brings `@noble/curves`, `@noble/post-quantum` and `@scure/base` (MIT). |
| [@noble/ciphers](https://www.npmjs.com/package/@noble/ciphers) | MIT | Encrypting vault entries in the browser |
| [@noble/hashes](https://www.npmjs.com/package/@noble/hashes) | MIT | Making keys and hashes for the vault |
| [@xterm/xterm](https://www.npmjs.com/package/@xterm/xterm) | MIT | A terminal in the browser |
| [@xterm/addon-fit](https://www.npmjs.com/package/@xterm/addon-fit) | MIT | Fitting the terminal to the window |
| [@xterm/addon-search](https://www.npmjs.com/package/@xterm/addon-search) | MIT | Finding text in the terminal |
| [@xterm/addon-unicode11](https://www.npmjs.com/package/@xterm/addon-unicode11) | MIT | How many columns each character takes |
| [@xterm/addon-web-links](https://www.npmjs.com/package/@xterm/addon-web-links) | MIT | Opening links in terminal output |
| [@xterm/addon-webgl](https://www.npmjs.com/package/@xterm/addon-webgl) | MIT | Drawing the terminal with the graphics card |
| [radix-ui](https://www.radix-ui.com/primitives) | MIT | Focus, menus and dialogs under our components |
| [react](https://react.dev) | MIT | Screens |
| [react-dom](https://react.dev) | MIT | Putting those screens on a page |
| [@tauri-apps/api](https://www.npmjs.com/package/@tauri-apps/api) | MIT or Apache-2.0 | Talking to the desktop and phone apps from a page |
| [pdfjs-dist](https://github.com/mozilla/pdf.js) | Apache-2.0 | The pages of a PDF on phones. It includes OpenJPEG (BSD-2-Clause), PDFium’s JBIG2 (BSD-3-Clause), qcms (MIT) and Adobe’s letter tables (BSD-3-Clause). |
| [react-reconciler](https://github.com/facebook/react/tree/main/packages/react-reconciler), `scheduler` | MIT | React without a page, for small apps |

## Only while building or testing

| Tool | License |
| --- | --- |
| [p256](https://github.com/RustCrypto/elliptic-curves), for a passkey in software | MIT or Apache-2.0 |
| [commonmark-spec](https://github.com/commonmark/commonmark-spec), Markdown examples read by a test and not copied here | CC-BY-SA-4.0 |
| Nine Word files from the tests of [Apache POI](https://github.com/apache/poi) and one from [python-docx](https://github.com/python-openxml/python-docx), in `packages/word/test/public` | Apache-2.0, MIT |
| Files with settings of well-known programs, in `crates/nbk-settings/tests/known`, each with where it is from | MIT, Apache-2.0, CC0-1.0, AGPL-3.0 |
| [playwright](https://playwright.dev), for trying the apps in a browser | Apache-2.0 |
| [rmcp](https://github.com/modelcontextprotocol/rust-sdk), the official client library for MCP | Apache-2.0 |
| [tauri-build](https://github.com/tauri-apps/tauri), to build each app from the shell | MIT or Apache-2.0 |
| [tauri-plugin](https://github.com/tauri-apps/tauri), to build the phone plugin | MIT or Apache-2.0 |
| [@tauri-apps/cli](https://www.npmjs.com/package/@tauri-apps/cli), to build and run the apps | MIT or Apache-2.0 |
| [typescript](https://www.typescriptlang.org), to check the types in the web apps | Apache-2.0 |
| [@types/node](https://www.npmjs.com/package/@types/node), types for Node.js | MIT |
| [@types/react](https://www.npmjs.com/package/@types/react), types for React | MIT |
| [@types/react-dom](https://www.npmjs.com/package/@types/react-dom), types for React in a browser | MIT |
| [ureq](https://github.com/algesten/ureq), to talk to the server in tests | MIT or Apache-2.0 |
| [turn-client-proto](https://github.com/ystreet/turn-proto), the other side of the relay in tests | MIT or Apache-2.0 |
| [vite](https://vite.dev), to build the web apps | MIT |
| [@vitejs/plugin-react](https://www.npmjs.com/package/@vitejs/plugin-react), to build React screens with Vite | MIT |
| [python-dateutil](https://github.com/dateutil/dateutil), only for the results in `drivers/calendar/tests/known` | Apache-2.0 and BSD-3-Clause |
