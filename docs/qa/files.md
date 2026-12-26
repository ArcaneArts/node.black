# Files

Opening files of every kind, changing them, and older versions. [How to start](../QA.md#start). All steps are for Dana, in a browser, unless they say something else. The dates in the demo count from the day it was made, so yours are different.

All steps were done on 26 December on a fresh demo, with a browser that a script moved, and the pictures were looked at. The ones about film, sound and a phone were done in Safari's engine as well. A star means that it needs something we do not have, such as a photo from a real camera.

## Pictures, film and sound

| ID | Do | What should happen |
| --- | --- | --- |
| FILE-1 | Open `launch / photos` | Each photo has a small picture in front of its name |
| FILE-2 | Open `02 rowing, from the breakwater.jpg`, and press the right arrow key | The photo is large. The key goes to the next one, and "3 of 4" at the top follows |
| FILE-3 | In a photo, press the target in the comment field, press a spot in the picture, write something and press Enter | A pin with your face stays on that spot, and the comment is beside the picture |
| FILE-4 | Open `06 rowing past.mp4`, and drag its bar to the middle | Somebody rows past. It goes on from where you let go |
| FILE-5 | Open `company / foghorn.wav` and play it | Two low notes |
| FILE-6 | Open `launch / poster.svg`, and drag the line at the bottom to its start | The first poster. "Back to now" and "Bring this back" appear |
| FILE-65 * | Put a photo of an iPhone (`.heic`) in a folder, and open it in Chrome or Firefox | It has a small picture in the list. Its page shows the photo the right way up, and says beside it that this is a copy. The download is the `.heic` |
| FILE-66 * | The same with a file of a camera, such as a `.dng`, `.cr3`, `.nef` or `.arw` | The picture the camera made of it |
| FILE-67 | Put a picture of 16 by 16 pixels in a folder and open it. Zoom in on a large photo with the plus key | Both have sharp squares and nothing blurred. Zoomed out, the photo is smooth |
| FILE-68 | In a photo press the target in the comment field, then the plus key, and at once a spot in the picture | The pin is on what was under the mouse |
| FILE-69 | On a server with `ffmpeg`, open an `.avi` or `.wmv`, and press "Make a copy that plays here" | It says how far it is, and then plays. The file itself is unchanged |
| FILE-70 * | The same on a computer that has no `ffmpeg` at all | It says what it is and that no browser plays it, and offers the download |

## Documents

| ID | Do | What should happen |
| --- | --- | --- |
| FILE-7 | Open `legal / lease of the boathouse.pdf` | The PDF, in the viewer of your browser |
| FILE-8 | Open the same PDF on a phone. Press twice on the table in it | The page is there, and it gets larger where you pressed. Twice again makes it whole |
| FILE-9 | On the phone, press the open book at the top | The text of the PDF, large enough to read. The button leads back |
| FILE-10 | On the phone, open `launch / photos / contact sheet.pdf` and scroll | Four pages of photos, and "4 of 4" at the end |
| FILE-11 | Open `legal / agreement with Aldersund.docx` | Its page, with a table, and a bar to change it. [Word files](word.md) has the steps for that |
| FILE-12 | Open `workshop / our first apprentice.odt` and `launch / talk at the boat fair.pptx` | The text of both. The talk says where each of its four slides starts |
| FILE-13 | Open `legal / call with the harbor office.rtf` | Headings, a list in a list, a table, a link, and a few words crossed out |
| FILE-14 | Open `launch / how many kits to cut.ipynb` | A notebook: words, code in color, and what the code printed |

## Quick look

Click a file once, so it is gray, and press Space. On a phone it is "Quick look" in the menu of a thing.

| ID | Do | What should happen |
| --- | --- | --- |
| FILE-75 | Choose a photo in a folder and press Space | It grows out of its row and fills nearly the whole window. The page behind it is dimmed, and the address stays |
| FILE-76 | Press the arrow down a few times, and then hold it | The next things, one after the other. In the list behind it the gray row goes along. Whatever you stop at is what you see |
| FILE-77 | Press Space. Open it again and press Escape, then the cross, then beside it, then Back in your browser | It goes back into its row each time, and the arrow keys work in the list right away. Back does not leave the folder |
| FILE-78 | Choose a note, press Space, click in its text and write a sentence with spaces in it. Press Escape and open the note | The buttons for formatting are at the bottom, "Saving" stands at the top for a moment, and your sentence is in the note |
| FILE-79 | Look at a long note and scroll | The text goes under the bar and gets blurred there |
| FILE-80 | Choose three things with Command or Control, and press Space | "1 of 3" or so at the top. The arrows only go through those three |
| FILE-81 | Look at a film, let it play, and press the arrow down | It began by itself, and there is a pause and a sound button at the top. Its sound ends when the next thing comes |
| FILE-82 | Look at an inbox with unread mail and at a channel with new messages | You see both. They are still unread in the sidebar |
| FILE-83 | Look at a folder, a calendar, a table, a repository, a form, an automation, a domain, a computer, a small app and a vault | Each shows what is in it or how it is doing. The vault only says its name |
| FILE-84 | In the bar press Share, close that, and choose Move in the three dots | Both open above it, and it is still there afterwards |
| FILE-85 | Press a file in the quick look of a folder | You are on the page of that file. Back leads to the list |
| FILE-86 | Type the beginning of a name with a space in it, such as `launch b`, in a list | It finds it. No quick look opens |
| FILE-87 | On a phone, open "Quick look" from the menu of a photo and pull it down | It fills the screen, follows your finger and is gone |

## Tables

| ID | Do | What should happen |
| --- | --- | --- |
| FILE-15 | Open `launch / price list.csv`, and press the first price | Rows and columns. At the bottom it says `B2 price` and the whole price |
| FILE-16 | Press the arrow keys | The frame around the cell moves |
| FILE-17 | Press `<>` at the top, write a new line such as `Test boat,1,only a try`, wait three seconds, and press the table at the top | The new line is in the table, and the history has a new version |
| FILE-18 | Drag the line at the bottom to the left | It says that earlier versions are shown as text. The button shows what that one said, and "Bring this back" brings it back |
| FILE-19 | Open `money / budget ….xlsx`, and press `Notes` at the bottom | The first sheet with its sums, then the second one |
| FILE-20 | Open `workshop / hull weights.tsv` | The same view for another kind of table |

## Calendars, mail and contacts

| ID | Do | What should happen |
| --- | --- | --- |
| FILE-21 | Open `launch / launch days.ics` | Three events, one of them repeats |
| FILE-22 | Press "Make a calendar from it" | A new calendar with them, in the Calendar app |
| FILE-23 | Open `legal / the light on the jetty.eml` | A letter the way its sender made it, with a picture of the jetty, and a PDF below it. A second picture, which would tell the sender that somebody looks, is not loaded |
| FILE-24 | Press the PDF in that letter | It opens like any other. Back leads to the letter |
| FILE-25 | Open `company / letters from the first year.mbox`, and press a letter | A list of three letters. Each opens like a letter of its own, with its subject at the top |
| FILE-26 | Open `workshop / suppliers.vcf` | Three suppliers with mail, phone and notes |

## Text, code and the web

| ID | Do | What should happen |
| --- | --- | --- |
| FILE-27 | Open `booking / opening hours.yaml`, and press `</>` at the top | Code in color, with line numbers. Click in it and type: it is saved by itself |
| FILE-28 | Open `workshop / from 6 to 7.diff` | A change with red and green lines |
| FILE-29 | Open `launch / announcement.html`, then press `<>` | The page as its author made it, then how it is written |

## Files with settings

| ID | Do | What should happen |
| --- | --- | --- |
| FILE-51 | Open `booking / settings.toml`, `sample bookings.json`, `wind at the harbor.xml`, and `workshop / steam box.yaml` | Names on the left and their values on the right: switches, numbers, texts. Sections fold |
| FILE-52 | In `settings.toml` change a text and a number, and press `</>` | The code says it, and every comment, empty line and quote is where it was |
| FILE-53 | Press Command Z or Control Z there, go back to the values, and press the arrow to the right at the top | The same undo in both. The last change is taken back, and then it is there again |
| FILE-54 | Open `booking / opening hours.yaml`. Give a text the value `no` | In the code it has quotes, so that nobody reads it as "no" |
| FILE-55 | Write `x` in a number, and press Tab | "This has to be a number", and the file is as it was. Escape brings the number back |
| FILE-56 | Turn a `.yaml` to the code, open another `.yml`, then a `.json`. Do the same on another device | YAML opens as code everywhere, and JSON as values |
| FILE-57 | At the end of a list of texts or numbers write something in "Add" and press Enter. Press the cross beside another | It is there, and the other is gone. In a list of sections there is no "Add" |
| FILE-58 | Upload `a: &x 1`, a new line, `b: *x`, a new line, `c: !secret d` as `x.yaml`, and press the value of `b` | It says why it cannot be changed here, and the press leads to its line in the code. The next YAML opens as values again |
| FILE-59 | Upload a `.json` with a comma missing | The code, with "Line 3 cannot be read" and that line marked. Repair it, and a button leads to the values |
| FILE-60 | Open the same `.yaml` in two windows, one with the values and one with the code. Type in a comment in one while you change values in the other | Nothing is lost on either side |
| FILE-61 | Drag the line at the bottom to the left, and open the file as somebody with only Read | The same view with the values of then, and nothing to press |
| FILE-62 | Write a word in "Find a setting" | Only what has it in its name or its value, with the sections around it |
| FILE-63 | Open `pnpm-lock.yaml` of this repository on a phone, open everything, and scroll | It is quick, every value has the width of the screen, and a line at the top says where you are |
| FILE-64 | `nbk do /booking/settings.toml`, and then `nbk do /booking/settings.toml set_value at=/nope value=1` | What `set_value` takes, and then the names that are there |

## Logs

| ID | Do | What should happen |
| --- | --- | --- |
| FILE-36 | Open `booking / errors.log` | It is at its end. Errors have a red mark and warnings a yellow one. The last arrow at the top right is on, which means that it follows the end |
| FILE-37 | In a terminal, with the address and the key of Claude that `nbk demo` printed: `(curl -s -H "Authorization: Bearer KEY" "ADDRESS/v1/read?ref=/booking/errors.log"; date -u +"%FT%TZ ERROR something new") > /tmp/errors.log`, then `curl -H "Authorization: Bearer KEY" --data-binary @/tmp/errors.log "ADDRESS/v1/write?ref=/booking/errors.log"` | The new line shows up by itself at the end |
| FILE-38 | Scroll up a little, and do FILE-37 again | Nothing moves. The arrow is off now. "To the end" leads to the new line. Press the arrow to follow the end again |
| FILE-39 | Press a line | At the bottom: when it was written, on your own clock if the line names its time zone, and how long after the line before |
| FILE-40 | Search for `station`, and press the number `×60`, or one like it, in front of a line | All of these lines, which differ only in the time. Pressing it again makes them one |
| FILE-41 | Press Command F or Control F, write a word, and press Enter a few times | How many lines have it, and it goes from one to the next, also into lines that were folded |
| FILE-42 | Press the button that wraps lines, and reload | Long lines wrap or go on to the right, and it stays that way on this device |
| FILE-43 | Press the clock, choose a time and "Go there" | The first line from then on, marked |
| FILE-44 | Pack a log with `gzip -k some.log`, put `some.log.gz` in a folder and open it | The same view, at the end of the log |
| FILE-45 | `echo new > /tmp/errors.log`, and send it as in FILE-37 while the log is open at its end | "The file was replaced, and this is the new one" |
| FILE-46 | Do FILE-36 and FILE-41 on a phone | Long lines wrap, and scrolling up quickly shows no gaps for longer than a moment |

## Archives, fonts and the rest

| ID | Do | What should happen |
| --- | --- | --- |
| FILE-30 | Open `workshop / kit, drawing 7.zip`, then `parts`, then `cutting list.csv` | The archive opens like a folder, without unpacking it. The table is in there, and Back goes step by step |
| FILE-31 | Reload the page there | The same table in the archive |
| FILE-47 | In that archive press `Size` and `Changed` at the top of the list | It is sorted by them |
| FILE-48 | Open a file in the archive and press the arrow down at the top | That file is downloaded, and not the archive |
| FILE-49 | Pack a film of some hundred MB: `zip film.zip film.mp4`. Put it in a folder, open it, open the film and drag its bar to the end | It starts within a second or two, and goes on from where you let go |
| FILE-50 | `zip -r all.zip` a folder that has a `.zip` or a `.log.gz` in it. Open them in there | An archive in an archive opens the same way, and a log is at its end |
| FILE-71 | Make a file called `.env` with this in it, and open it: `# boats`, `export HOST="harbor"`, `PORT=1`, each on a line | Two names with dots where the values are. The eye shows one for half a minute, and it is covered at once when you go to another tab |
| FILE-72 | Press `HOST`, and paste somewhere. Paste again after a minute | `harbor`, and then nothing. In Safari the clipboard is emptied with the first press in the page after that minute |
| FILE-73 | Open the menu beside `HOST`, press "Change", write `two words` as its value and save. Then press the button that shows how it is written | `export HOST="two words"`. The comment, the order and the quotes are what they were |
| FILE-74 | Pick two variables and press "Copy 2". Paste into a new file `.env.local` | Both as lines of a `.env`. The new file opens the same way |
| FILE-32 | Open `launch / letters for the bow.ttf` | All letters of the font, and a sentence in five sizes |
| FILE-33 | Put a file of a kind nobody knows in a folder and open it. `head -c 3000 /dev/urandom > thing.qqq` makes one | "No preview for this kind of file yet", and a button to download it |
| FILE-34 | Search for `oarlocks` | The price list is found by a word in it |
| FILE-35 | In a terminal, with the address and the key of Claude that `nbk demo` printed: `curl -G ADDRESS/v1/read -H "Authorization: Bearer KEY" --data-urlencode "ref=/launch/talk at the boat fair.pptx/text.md"` | The text of the slides as Markdown, which is what an AI reads. The same with `/legal/lease of the boathouse.pdf/text.md` is refused, because Claude has no access there |

## What does not work yet

- Excel, PowerPoint and OpenDocument files are for reading here. Changing them happens in the program that made them.
- A table cannot be sorted or searched on its page, and a CSV is changed as text.
- A file in an archive or a letter cannot be changed, and has no history.
- A letter that is a file never shows pictures from outside.
- PDFs that open without a password but forbid printing show their pages, and their text cannot be read by the search or an AI.

More is in [KNOWN.md](../KNOWN.md), under "File formats".

## Never tested

- A quick look with a real reader for the blind.
- A real phone or tablet. Steps for a phone were done in a browser window of that size.
- Photos and films from a real iPhone, and files of real cameras. The ones we tried were made by our own code, by macOS and by ffmpeg.
- Files saved by a real Word, Excel or PowerPoint. The ones in the demo are made by our own code.
- Firefox. Everything was done in the engines of Safari and Chrome.
- Windows.
