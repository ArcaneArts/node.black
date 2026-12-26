#!/bin/bash
# The real app on the real demo, on a Mac where somebody may be working. Nothing comes in front, and
# everything is in a folder of its own: a home, a keychain, the demo. All of it is gone at the end.
#
#   apps/desktop/real/run.sh node.black.app/Contents/MacOS/nbk-main nbk
#
# The app has to be a build for ourselves, which `node apps/shell/app.ts main desktop` makes.
set -u
here=$(cd "$(dirname "$0")" && pwd)
app=$1 nbk=$2 port=${3:-4871}
all=$(mktemp -d "${TMPDIR:-/tmp}/nbk-real.XXXXXX")
home=$all/home drive=$all/drive said=$all/said.txt disk=$home/node.black server=http://127.0.0.1:$port
mkdir -p "$home/Library/Keychains" "$home/Library/Preferences" "$drive"
wrong=0

# A keychain nobody else has. The one of this person is never asked, so it never asks them.
own() { HOME=$home security "$@"; }
ring=$home/Library/Keychains/trial.keychain-db
own create-keychain -p trial "$ring" && own default-keychain -s "$ring" && own list-keychains -s "$ring" \
  && own unlock-keychain -p trial "$ring" && own set-keychain-settings "$ring" || exit 1

serve() { "$nbk" demo --folder "$all/demo" --listen 127.0.0.1:$port >> "$all/demo.txt" 2>&1 & demo=$!; soon 'curl -s $server/auth/about | grep -q node_black' "the server is there"; }
start() { HOME=$home CFFIXED_USER_HOME=$home NBK_DRIVE=$drive "$app" "$@" >> "$said" 2>&1 & running=$!; }
# Ends one of ours and waits until it is gone.
stop() { kill "$1" 2>/dev/null; wait "$1" 2>/dev/null; }
finish() {
  stop "${running:-0}"; stop "${demo:-0}"; own delete-keychain "$ring" 2>/dev/null; rm -rf "$all"
  # macOS writes down every app that runs, with its links and its place in the menu of Finder.
  [ "$known" = 0 ] && "$register" -u "$bundle"
}
register=/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister
bundle=${app%/Contents/MacOS/*}
known=$("$register" -dump | grep -cF "$bundle (")
trap finish EXIT

fine() { echo "  ok    $1"; }
no() { echo "  WRONG $1"; wrong=1; }
# Something is so within a minute.
soon() { local from=$SECONDS; until eval "$1" 2>/dev/null; do if ((SECONDS - from > 60)); then no "$2"; return 1; fi; sleep 0.1; done; fine "$2 ($((SECONDS - from)) s)"; }
is() { if eval "$1"; then fine "$2"; else no "$2"; fi; }

# The key of the app, the way Git asks for it. Never with `security`: that is another program, and
# macOS would ask whoever sits here whether it may.
key_of_app() { printf 'protocol=http\nhost=127.0.0.1:%s\n\n' "$port" | HOME=$home CFFIXED_USER_HOME=$home "$app" git-credential "$home/Library/Application Support/black.node.main" get | sed -n 's/^password=//p'; }

turn=0
# Does something in a window of the app, `main` or `tray`, and prints what came of it.
page() {
  local id=$1-$((turn += 1))-$RANDOM; { cat "$here/person.js"; echo "$2"; } > "$drive/$id.new"; mv "$drive/$id.new" "$drive/$id.js"
  local came; for _ in $(seq 1300); do came=$(grep "^$id: " "$said") && break; sleep 0.1; done; came=${came#"$id: "}
  # Whoever throws the answer away still hears that something on the page did not work.
  case ${came:-nothing} in failed,*|nothing) echo "  WRONG in the page: ${came:-it never answered}, after: ${2:0:120}" | tee -a "$all/failed" >&2 ;; esac
  echo "$came"
}
# The demo prints a link for everybody. This is the end of it.
code() { sed -n "s|.*/in/\($1-[^ ]*\).*|\1|p" "$all/demo.txt" | tail -1; }
# Somebody in a browser does one operation.
ask() {
  local key=$all/key-$1
  [ -s "$key" ] || curl -s "$server/auth/code" -H 'content-type: application/json' -d "{\"code\":\"$(code $1)\",\"app\":\"a browser\"}" | sed 's/.*"key":"\([^"]*\)".*/\1/' > "$key"
  curl -s "$server/v1/$2" -H "authorization: Bearer $(cat "$key")" -H 'content-type: application/json' -d "$3"
}
reads() { ask sam read "{\"ref\":\"$1\"}"; }
tray() { page tray 'return seen()'; }
# With the link of the demo, in the place of an address.
sign_in() { page main "await fill('Address', '$server/in/$(code $1)'); await press('Continue'); await press('Go on without protection'); return shows('$2')"; }
leave() { page main 'const { invoke } = window.__TAURI__.core; await invoke("auth", { step: "sign_out", with: {} }); location.reload(); return 1' > /dev/null; sleep 2; }

echo "The first start"
serve; start; soon 'grep -q "has a page" "$said"' "a page comes up"
for one in "hello there|This is no address" "127.0.0.1:9|Nobody answers at 127.0.0.1:9" "127.0.0.1:$port|is not protected"; do
  is "page main 'await fill(\"Address\", \"${one%%|*}\"); await press(\"Continue\"); return shows(\"${one#*|}\")' | grep -q '${one#*|}'" "${one%%|*}: ${one#*|}"
done
page main 'location.reload(); return 1' > /dev/null; sleep 2
is "sign_in sam 'Your own folder' | grep -q 'always be on'" "Sam is asked what to keep"
page main 'await until(() => seen().includes("booking")); [...document.querySelectorAll("[role=switch]")].find((it) => it.closest("label, div")?.innerText.startsWith("booking") || document.getElementById(it.getAttribute("aria-labelledby") ?? "")?.innerText.startsWith("booking"))?.click(); await wait(100); await press("Done"); return 1' > /dev/null
soon '[ -f "$disk/booking/settings.toml" ] && [ -f "$disk/sam/what Claude may do.md" ]' "both folders are on the disk"

echo "Both ways"
echo "wind at seven" >> "$disk/booking/how it works.md"; soon 'reads "/booking/how it works.md" | grep -q "wind at seven"' "changed on the disk"
mkdir "$disk/booking/photos"; head -c 6000000 /dev/urandom > "$disk/booking/photos/pier.bin"; soon 'ask sam get "{\"ref\":\"/booking/photos/pier.bin\"}" | grep -q 6000000' "a new folder with 6 MB"
ask sam create '{"in":"/booking","name":"elsewhere.md","text":"one\ntwo\n"}' > /dev/null; soon '[ -f "$disk/booking/elsewhere.md" ]' "made in a browser"
ask sam move '{"ref":"/booking/elsewhere.md","name":"both.md"}' > /dev/null; soon '[ -f "$disk/booking/both.md" ] && [ ! -e "$disk/booking/elsewhere.md" ]' "renamed in a browser"
rm -r "$disk/booking/photos"; soon 'ask sam get "{\"ref\":\"/booking/photos\"}" | grep -q not_found' "deleted on the disk"

sam=$(ask sam me '{}' | sed 's/.*"user":{"id":"\([^"]*\)".*/\1/')
ask dana comment "{\"ref\":\"/booking/how it works.md\",\"text\":\"[@Sam](node:$sam) is this right?\"}" > /dev/null; soon 'grep "^notice: " "$said" | grep -q Dana' "Dana mentions Sam, and a notice says so"

echo "A repository is a checkout"
boats=$disk/booking/boathouse
theirs() { HOME=$home git -C "$boats" -c user.name=Sam -c user.email=sam@tidewater.example -c credential.interactive=false "$@"; }
soon '[ -d "$boats/.git" ] && [ -z "$(theirs status --porcelain)" ]' "the one in booking has its files here"
theirs log --oneline -1 > /dev/null; is '[ "$(theirs rev-parse HEAD)" = "$(theirs rev-parse @{upstream})" ]' "it is where the server is"
echo "wind at eight" > "$boats/from the Mac.md"; theirs switch -qc from-the-mac && theirs add . && theirs commit -qm "From the Mac" && theirs push -qu origin from-the-mac 2>> "$said"
is 'theirs ls-remote origin from-the-mac 2>> "$said" | grep -q "$(theirs rev-parse HEAD)"' "Git in a terminal pushes, and nobody typed a key"
key=$(key_of_app); is '[ -n "$key" ] && ! grep -rqF "$key" "$boats/.git"' "and the key is in none of its files"
soon 'tray | grep -q "boathouse | On from-the-mac"' "the tray says which branch"
echo "wind at nine" >> "$boats/README.md"; soon 'tray | grep -q "1 changed file not pushed"' "a change that is not committed is no trouble, and is said"
was=$(theirs rev-parse HEAD); ask sam call '{"ref":"/booking/boathouse/from-the-mac/from the Mac.md","action":"write_file","input":{"text":"from the app\n","message":"From the app"}}' > /dev/null; sleep 75
is '[ "$(theirs rev-parse HEAD)" = "$was" ] && grep -q "wind at nine" "$boats/README.md"' "a new commit waits as long as that change is there"
theirs checkout -q README.md; sleep 30; soon '[ "$(theirs rev-parse HEAD)" != "$was" ] && grep -q "from the app" "$boats/from the Mac.md"' "and comes once it is gone"

echo "Without a server, halfway through"
head -c 40000000 /dev/urandom > "$disk/booking/large.bin"; sleep 1; stop $demo
soon 'tray | grep -q "No connection"' "the tray says so"
echo "on the Mac" >> "$disk/booking/both.md"; echo "on a train" > "$disk/booking/train.md"; sleep 3
serve; ask sam write '{"ref":"/booking/both.md","text":"one\ntwo, in a browser\n"}' > /dev/null
soon 'reads /booking/train.md | grep -q "on a train"' "what was written meanwhile arrives"
soon '[ "$(curl -s "$server/v1/read?ref=/booking/large.bin" -H "authorization: Bearer $(cat "$all/key-sam")" | shasum)" = "$(shasum < "$disk/booking/large.bin")" ]' "40 MB arrive whole"
soon 'cat "$disk"/booking/both*.md | grep -q "in a browser" && cat "$disk"/booking/both*.md | grep -q "on the Mac"' "changed on both sides, both are kept"
soon 'tray | grep -q "Everything is in step"' "and everything is in step"

echo "The lid is closed for a while"
# As far as anybody can tell without sending the whole Mac to sleep: the app does not run, and the clock goes on.
kill -STOP $running; ask sam write '{"ref":"/booking/train.md","text":"written elsewhere\n"}' > /dev/null; echo "right before it closed" > "$disk/booking/lid.md"; sleep 25; kill -CONT $running
soon 'grep -q "written elsewhere" "$disk/booking/train.md"' "what others did is here at once"; soon 'reads /booking/lid.md | grep -q "right before"' "and what was saved last goes out"

echo "Pause, and off this Mac"
page tray 'await press("More for Pause"); await press("For an hour"); return 1' > /dev/null; soon 'tray | grep -q "^.Paused"' "paused"
echo "later" > "$disk/booking/later.md"; sleep 4; is 'reads /booking/later.md | grep -q not_found' "nothing goes out"
page tray 'await press("Go on"); return 1' > /dev/null; soon 'reads /booking/later.md | grep -q later' "and goes out after that"
page main 'const { invoke } = window.__TAURI__.core; await invoke("always", { ref: (await invoke("run", { op: "get", input: { ref: "/booking" } })).ref, on: false }); return 1' > /dev/null
soon '[ ! -e "$disk/booking" ]' "always sync is off, so it leaves the disk, and the checkout as well"; is 'reads /booking/later.md | grep -q later' "and nothing leaves the server"

echo "A folder somebody has"
mkdir -p "$home/Documents/Sail plans"; echo "main sail" > "$home/Documents/Sail plans/plan.txt"; echo "$home/Documents/Sail plans" > "$drive/pick"
page tray 'if (!find("Sync a folder")) await press("More for Everything is in step"); await press("Sync a folder"); return 1' > /dev/null
soon 'reads "/avatars/sam/Sail plans/plan.txt" | grep -q "main sail"' "is in Sam's own folder"; soon 'grep -q "notice: Sail plans is syncing" "$said"' "and a notice says who can open it"

is '[ "$(ls "$disk/sam" | grep -c Sail)" = 0 ]' "on this Mac it is there once"
echo "storm sail" > "$home/Documents/Sail plans/plan.txt"; soon 'reads "/avatars/sam/Sail plans/plan.txt" | grep -q "storm sail"' "changed here"
ask sam create '{"in":"/avatars/sam/Sail plans","name":"jib.txt","text":"small"}' > /dev/null; soon '[ -f "$home/Documents/Sail plans/jib.txt" ]' "and made in a browser"
mkdir "$home/Documents/Old charts"; echo "1994" > "$home/Documents/Old charts/year.txt"; echo "$home/Documents/Old charts" > "$drive/pick"
page main 'const { invoke } = window.__TAURI__.core; const to = await invoke("run", { op: "get", input: { ref: "/workshop" } }); return invoke("plugin:desktop|bring", { into: to.ref.slice(5) })' > /dev/null
soon 'reads "/workshop/Old charts/year.txt" | grep -q 1994' "another one goes into the workshop"
page tray 'await press("More for Old charts"); await press("Stop syncing"); return 1' > /dev/null; soon '[ "$(page main "return (await window.__TAURI__.core.invoke(\"plugin:desktop|on_disk\")).length")" = 2 ]' "and is not synced any more"
echo "1995" > "$home/Documents/Old charts/year.txt"; sleep 4; is 'reads "/workshop/Old charts/year.txt" | grep -q 1994 && [ -f "$home/Documents/Old charts/year.txt" ]' "both sides keep what they have"

echo "Somebody else, and back"
stop $running; echo "while it was off" > "$disk/sam/off.md"; start --quiet; soon 'reads /avatars/sam/off.md | grep -q "was off"' "started without a window, it goes on"
stop $running; start; sleep 5; leave; is 'tray | grep -q "Signed out"' "signed out"; echo "signed out" > "$disk/sam/out.md"
is "sign_in jo 'Your own folder' | grep -q 'always be on'" "Jo is asked as well"; page main 'await press("Done"); return 1' > /dev/null; soon '[ -f "$disk/jo/answers.md" ]' "and has a folder of their own"
is 'reads /avatars/sam/out.md | grep -q not_found' "nothing of Sam goes out for Jo"; leave
sign_in sam 'Shared with me' > /dev/null; soon 'reads /avatars/sam/out.md | grep -q "signed out"' "Sam is back, and goes on"

echo "Cut off"
stop $demo; sleep 6; echo "never sent" > "$disk/sam/lost at sea.md"; echo "never sent" > "$home/Documents/Sail plans/late.txt"; soon 'tray | grep -q "when it is back"' "it waits"
stop $running; serve; for one in $(ask sam connections '{}' | grep -o '"id":"c1[a-z0-9]*","user":{[^}]*},"name":"node.black on' | cut -d'"' -f4); do ask sam set_connection "{\"id\":\"$one\",\"on\":false}" > /dev/null; done
start; soon 'tray | grep -q "was cut off"' "the tray says so"
soon '[ ! -e "$disk/sam/what Claude may do.md" ]' "what the server has leaves the disk"
is '[ -f "$disk/sam/lost at sea.md" ] && [ -f "$home/Documents/Sail plans/late.txt" ] && [ -f "$home/Documents/Sail plans/plan.txt" ]' "what was never sent stays, and so does the folder they had"

[ -s "$all/failed" ] && wrong=1
if ((wrong)); then echo "What the app said:"; grep -v "^main-\|^tray-" "$said" | tail -20; fi
exit $wrong
