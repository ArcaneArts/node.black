# Forms

The driver behind forms: somebody puts questions together, and others answer them, with an account or with nothing but a link. [docs/DRIVERS.md](../../docs/DRIVERS.md) says what a driver is.

A form is a node. What is in it are records, so undo, history and sync work on all of them.

| Record | Is |
| --- | --- |
| `about` | The form itself: what stands above it, what is said once it is sent, whether it is closed and what it says then |
| `question` | One question: its words, its type, its choices, and when it is asked |
| `answer` | What somebody sent, with the questions as they were then |
| `bell` | Whether one person wants to hear of new answers. Whoever made the form does until they say otherwise. |

## Questions

`text`, `long_text`, `number`, `date`, `time`, `yes_no`, `one_of`, `several_of`, `files`, and `node`, which is something in the organization of one kind, such as one of your calendars.

A question can be asked, or have to be answered, only if an earlier one was answered in a certain way:

```json
{ "label": "What do you eat?", "type": "several_of", "options": ["Fish", "Soup"],
  "show": { "question": "<the ID of an earlier one>", "is": "is", "value": true } }
```

`is` can be `is`, `is_not`, `has`, `above`, `below`, `filled` or `empty`. The order decides what is earlier, so a question cannot be moved above one it depends on. What is not asked is not kept, whatever was sent.

## Answers

- **They keep the questions as they were.** Changing or removing one changes no answer.
- **They are not nodes.** They are listed below the form, as `Rosa Blum t7h2kq`, with their files in them. The last word is their number, which no other one has. `answers.csv` below the form is all of them as a table, `text.md` below an answer is one to read.
- **Read sees all of them. Write can delete them, and changes none.** Whoever sent one can change it for an hour. Then it is sealed.
- **Nothing in them runs.** They are shown as plain words. In the CSV, a cell that a spreadsheet would take for a formula begins with a `'`.

## With only a link

A link to the form itself, made where access is shown, takes answers from anybody. One to a folder it is in does not. `show_form`, `fill_in` and `my_answer` are the actions they can use. They are not asked for something in the organization, and nothing they are told comes from anybody else.

The first answer gives them a key, and only its hash is kept. The page puts it in a cookie for that link, for an hour, and offers to change the answer. Anybody without the key is told the same as if there was no answer.

| Limit | |
| --- | --- |
| A text, a long text | 2,000 and 20,000 characters |
| Files | 10 with a question, 20 with an answer |
| One file from somebody without an account | 25 MB |
| From one address in an hour | 120 answers, 200 files, 1 GB |
| Notices about strangers | None after 20 answers in an hour |

The first two are in this driver, the others in the server and the core.

## From a script

```sh
nbk do "/launch/test rows" fill_in --values '{ "Your name": "Rosa" }'
nbk cat "/launch/test rows/answers.csv"
```

Questions can be named by their words or by their ID.
