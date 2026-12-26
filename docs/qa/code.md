# Code

On the demo, as Sam unless a step says who. The repository is `/booking/boathouse`.

## Looking around

| ID | Do | What should happen |
| --- | --- | --- |
| CODE-1 | Press Code in the sidebar | One line for each repository you can open. `boathouse` is there, with where it is. |
| CODE-2 | Open `boathouse` | Its files, folders first, each with the last commit that changed it and when. The README is below them. |
| CODE-3 | Open `src`, then `holds.rs` | The code in its colors, with numbers for the lines. On the right the commits that changed it. |
| CODE-4 | Mark a few lines, open the three dots, and choose "Copy link to these lines". Open the link in another tab | The same file, with those lines marked. |
| CODE-5 | Choose "Copy link to this version" and open that | The same file. The address has a long ID in it and not the name of a branch, so it stays the same when the branch goes on. |
| CODE-6 | Press the clock at the top right of the file | Every commit that changed this file, by day. |
| CODE-7 | Open "Hold a slot for ten minutes" | Who did it and when, and the files it changed with how many lines came and went. |
| CODE-8 | Press one of the files | What changed in it, line by line. What did not change is folded. |
| CODE-9 | Press "All files at this commit" | The files as they were then. `letters.rs` is not there yet. |
| CODE-10 | Go back to the repository and press Branches | `low-tide` and `both-boats`, with how far they are from the main one, and the tag `trial-1`. |
| CODE-11 | Open the three dots and choose "New branch", with the name `mine` | It is in the list of branches. |

## Searching, and who wrote it

| ID | Do | What should happen |
| --- | --- | --- |
| CODE-22 | In the repository, press Search and type `ten minutes` | Every line with these words, with its file and number. |
| CODE-23 | Search for `pub fn` and open a line in `holds.rs` | The file, at that line. On the right it says who wrote it and with which commit. |
| CODE-24 | Press another line | It says who wrote that one. |
| CODE-25 | Go back | The search is there as you left it. |

## Changing a file

| ID | Do | What should happen |
| --- | --- | --- |
| CODE-26 | Open `src/holds.rs` on `main` and press the pencil. Type something at the end and press Save, twice | It is refused, because `main` only changes through a pull request. What you typed is still there. |
| CODE-27 | In the same dialog, choose "On a new branch, and ask for a review" | A pull request opens, with your change in it. |
| CODE-28 | Open the same file on that new branch, change it again and save | "Saved on …". The file shows it, and the pull request has one more commit. |
| CODE-29 | Open the three dots and choose "Rename or move this file", to `src/held.rs` | It opens under its new name. |
| CODE-30 | Open the three dots and choose "Remove this file" | The folder without it. |

## Pull requests

| ID | Do | What should happen |
| --- | --- | --- |
| CODE-12 | Press Pull requests | Three are open, each with who made it: Claude, Lee, and Sam. The one from Sam has another picture in front, because it is a draft. |
| CODE-13 | Open "Say in the evening letter when the tide is low" | Who wants what, why, and what stands in the way: it has no approval, and the tests failed. |
| CODE-14 | Press Changes. Point at a line, or tap it. Press the plus that shows beside its number and write something | Your face stands beside that line, and the comment is on the right. |
| CODE-15 | Press "Mark as seen" | The file folds away, and the line at the top counts it. |
| CODE-16 | Press About, then Approve | Your approval is under Reviews, and "0 of 1 approvals" is gone. |
| CODE-17 | Press Merge | Every way is gray and says that the tests failed. |
| CODE-18 | In the list, choose "Merged and closed", and open "Check the hold again when the name is written" | Claude made it and Sam merged it. The approval says what Sam wrote. |
| CODE-19 | Sign in as Mika and open "Show both boats side by side" | It is not finished, and what Mika wrote about narrow phones is in the list of reviews. |
| CODE-20 | As Sam, press "New pull request" and choose `mine` | It says that there is nothing in it that the other branch does not have. |

## Conflicts

Both `main` and the branch of Lee changed the same places. Steps 31 to 38 belong together. Do them once on a computer and once on a phone or in a narrow window. `nbk demo --reset` brings the conflict back.

| ID | Do | What should happen |
| --- | --- | --- |
| CODE-31 | As Sam, press Pull requests and open "Say it the way Jo says it" | "3 files conflict with main." stands at the top, with "Choose what stays". |
| CODE-32 | Press "Choose what stays" | `README.md` and `src/letters.rs` show the place in both branches, beside each other, and below each other where it is narrow. `docs/door.md` says that `main` removed it. "Save on word-of-jo" is gray, and says how many files are left. |
| CODE-33 | At `README.md`, press Both, then "See the whole file" | The whole file as it will be, with both sentences at its end. Nobody can type in it. "Back to choosing" leads back. |
| CODE-34 | At `src/letters.rs`, press "My own" and write another sentence. Press Changes, and then Conflicts | Your words are still there. "2 of 3 files done." |
| CODE-35 | In another browser as Lee, open `README.md` on `word-of-jo`, press the pencil, change the sentence about Jo and save it there | Sam sees the new sentence without loading the page, and has to choose at `README.md` again. What Sam wrote in `src/letters.rs` is still there. |
| CODE-36 | As Sam, press `word-of-jo` at `README.md` and "Keep the file" at `docs/door.md`. Press "Save on word-of-jo" | The changes of the pull request, with what you chose in them. Nothing says that it conflicts. |
| CODE-37 | Press Undo | The three conflicts are back. |
| CODE-38 | Press "Choose what stays". Under "Wherever you chose nothing", press `main`, and save | It is saved at once. `docs/door.md` is gone on `word-of-jo`. |
| CODE-39 | As Jo, who can only read here, open a pull request that conflicts, and press Conflicts | Jo sees both versions and can choose nothing. After CODE-38 none conflicts any more, so do this one before, or press Undo there. |

`pnpm --dir apps/web check:code` does these steps and the next ones. After that it pushes conflicts that the demo does not have: two pictures, a file that both renamed, a link, a folder where the other branch has a file, a last line without an end, a very long name of a branch, and 1,200 files at once.

## Releases, and what is protected

| ID | Do | What should happen |
| --- | --- | --- |
| CODE-40 | Press Branches, then "New release". Write `v1` as the tag, a title and a text | It is in the list of releases, and pressing it shows the text. The tag `v1` is there too. |
| CODE-41 | Open the three dots of the release, choose "Add a file" and pick one. Then press the file | It is downloaded. |
| CODE-42 | Look at Protected | `main`, with everything that has to be true before it changes. Its three dots change or end that. |
| CODE-43 | Clone the repository, and commit something. Choose "Copy link" in its three dots: the link has the ID behind `/node/`. Then `git push http://localhost:4748/git/node:<that ID>.git/unfinished HEAD:refs/heads/laptop/main`. Git asks for a name, `sam`, and a password: a key from Sam's page, below "Connect an AI", "A key for a script", which may also change things | The files of the repository have below them "Not finished, on your computers", with the files. Nobody else sees it, also not somebody with Admin. |

## With git

| ID | Do | What should happen |
| --- | --- | --- |
| CODE-21 | Open the three dots of the repository and choose Clone | Two commands to copy: one with an SSH key, one with a name and a password. Both addresses end in `.git`. |
| CODE-44 | Press "Add an SSH key" there, and paste what the command in the dialog prints | It says that your key can fetch and push now. On your own page it is among what is connected. |
| CODE-45 | Copy the command under "With an SSH key" into a terminal | It asks whether you know the server and shows a fingerprint. It is the one in the dialog, and the one that `nbk demo` printed. Say yes, and the files arrive. |
| CODE-46 | Change something, commit, and `git push` | The commit is in the app at once. History says "through" and the name of the key. |
| CODE-47 | Type `ssh -p 4722 git@localhost`, or the port that `nbk demo` printed if another program has that one | It says that the key works and for whom, and that there is no shell. |
| CODE-48 | On your own page, cut the key off, and `git fetch` | "Permission denied (publickey)". |
| CODE-49 | Clone something that is not there, and a repository you cannot open | The same words for both. |

## What does not work yet

- Adding a file has no page. See [KNOWN.md](../KNOWN.md#repositories).
- The faces in a commit are empty rings, because Git only knows a name.

## Never tested

- Phones other than a narrow window in Chromium and in WebKit.
- Pushing and cloning from a computer that is not this one. The tests of the program do it with the real `git` on one computer.
