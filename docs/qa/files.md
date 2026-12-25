# Files

Opening files of every kind, changing them, and older versions. [How to start](../QA.md#start). All steps are for Dana, in a browser, unless they say something else. The dates in the demo count from the day it was made, so yours are different.

## Pictures, film and sound

| ID | Do | What should happen |
| --- | --- | --- |
| FILE-1 | Open `launch / photos` | Each photo has a small picture in front of its name |
| FILE-2 | Open `02 rowing, from the breakwater.jpg`, and press the right arrow key | The photo is large. The key goes to the next one, and "3 of 4" at the top follows |
| FILE-3 | In a photo, press the target in the comment field, press a spot in the picture, write something and press Enter | A pin with your face stays on that spot, and the comment is beside the picture |
| FILE-4 | Open `06 rowing past.mp4`, and drag its bar to the middle | Somebody rows past. It goes on from where you let go |
| FILE-5 | Open `company / foghorn.wav` and play it | Two low notes |
| FILE-6 | Open `launch / poster.svg`, and drag the line at the bottom to its start | The first poster. "Back to now" and "Bring this back" appear |

## Documents

| ID | Do | What should happen |
| --- | --- | --- |
| FILE-7 | Open `legal / lease of the boathouse.pdf` | The PDF, in the viewer of your browser |
| FILE-8 | Open the same PDF on a phone. Press twice on the table in it | The page is there, and it gets larger where you pressed. Twice again makes it whole |
| FILE-9 | On the phone, press the open book at the top | The text of the PDF, large enough to read. The button leads back |
| FILE-10 | On the phone, open `launch / photos / contact sheet.pdf` and scroll | Four pages of photos, and "4 of 4" at the end |
| FILE-11 | Open `legal / agreement with Aldersund.docx` | The text of the Word file with its table |
| FILE-12 | Open `workshop / our first apprentice.odt` and `launch / talk at the boat fair.pptx` | The text of both. The talk says where each of its four slides starts |
| FILE-13 | Open `legal / call with the harbor office.rtf` | Headings, a list in a list, a table, a link, and a few words crossed out |
| FILE-14 | Open `launch / how many kits to cut.ipynb` | A notebook: words, code in color, and what the code printed |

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
| FILE-27 | Open `booking / opening hours.yaml`, `settings.toml`, `sample bookings.json` and `wind at the harbor.xml` | Code in color, with line numbers. Click in one and type: it is saved by itself |
| FILE-28 | Open `booking / errors.log` and `workshop / from 6 to 7.diff` | A log with long lines folded, and a change with red and green lines |
| FILE-29 | Open `launch / announcement.html`, then press `<>` | The page as its author made it, then how it is written |

## Archives, fonts and the rest

| ID | Do | What should happen |
| --- | --- | --- |
| FILE-30 | Open `workshop / kit, drawing 7.zip`, then `parts`, then `cutting list.csv` | The archive opens like a folder, without unpacking it. The table is in there, and Back goes step by step |
| FILE-31 | Reload the page there | The same table in the archive |
| FILE-32 | Open `launch / letters for the bow.ttf` | All letters of the font, and a sentence in five sizes |
| FILE-33 | Put a file of a kind nobody knows in a folder and open it | "No preview for this kind of file yet", and a button to download it |
| FILE-34 | Search for `oarlocks` | The price list is found by a word in it |
| FILE-35 | In a terminal, with the address and the key of Claude that `nbk demo` printed: `curl -G ADDRESS/v1/read -H "Authorization: Bearer KEY" --data-urlencode "ref=/launch/talk at the boat fair.pptx/text.md"` | The text of the slides as Markdown, which is what an AI reads. The same with `/legal/lease of the boathouse.pdf/text.md` is refused, because Claude has no access there |

## What does not work yet

- Rich text, Word, Excel, PowerPoint and OpenDocument files are for reading here. Changing them happens in the program that made them.
- A table cannot be sorted or searched on its page, and a CSV is changed as text.
- A file in an archive or a letter cannot be changed, and has no history.
- Photos in HEIC, as iPhones take them, have no small picture, and only Safari shows them.
- A letter that is a file never shows pictures from outside.
- PDFs that open without a password but forbid printing show their pages, and their text cannot be read by the search or an AI.

More is in [KNOWN.md](../KNOWN.md), under "File formats".

## Never tested

- A real phone or tablet. Steps for a phone were done in a browser window of that size.
- Files saved by a real Word, Excel or PowerPoint. The ones in the demo are made by our own code.
- Firefox. Everything was done in the engines of Safari and Chrome.
- Windows.
