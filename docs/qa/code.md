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
| CODE-12 | Press Pull requests | Two are open: one from Claude, and a draft from Sam. |
| CODE-13 | Open "Say in the evening letter when the tide is low" | Who wants what, why, and what stands in the way: it has no approval, and the tests failed. |
| CODE-14 | Press Changes. Point at a line, press the plus beside it and write something | Your face stands beside that line, and the comment is on the right. |
| CODE-15 | Press "Mark as seen" | The file folds away, and the line at the top counts it. |
| CODE-16 | Press About, then Approve | Your approval is in the list, and the page does not ask for one any more. |
| CODE-17 | Press Merge | Every way is gray and says that the tests failed. |
| CODE-18 | In the list, choose "Merged and closed", and open "Check the hold again when the name is written" | Claude made it and Sam merged it. The approval says what Sam wrote. |
| CODE-19 | Sign in as Mika and open "Show both boats side by side" | It is not finished, and what Mika wrote about narrow phones is in the list of reviews. |
| CODE-20 | As Sam, press "New pull request" and choose `mine` | It says that there is nothing in it that the other branch does not have. |

## With git

| ID | Do | What should happen |
| --- | --- | --- |
| CODE-21 | Open the three dots of the repository and choose Clone | Two commands to copy: one with an SSH key, one with a name and a password. Both addresses end in `.git`. |
| CODE-22 | Press "Add an SSH key" there, and paste what the command in the dialog prints | It says that your key can fetch and push now. On your own page it is among what is connected. |
| CODE-23 | Copy the command under "With an SSH key" into a terminal | It asks whether you know the server and shows a fingerprint. It is the one in the dialog, and the one that `nbk demo` printed. Say yes, and the files arrive. |
| CODE-24 | Change something, commit, and `git push` | The commit is in the app at once. History says "through" and the name of the key. |
| CODE-25 | Type `ssh -p 4722 git@localhost` | It says that the key works and for whom, and that there is no shell. |
| CODE-26 | On your own page, cut the key off, and `git fetch` | "Permission denied (publickey)". |
| CODE-27 | Clone something that is not there, and a repository you cannot open | The same words for both. |

## What does not work yet

- Solving conflicts, adding a file and a list of what is protected have no page. See [KNOWN.md](../KNOWN.md#repositories).
- The faces in a commit are empty rings, because Git only knows a name.

## Never tested

- Phones other than a narrow window in Chromium.
- Pushing and cloning from a computer that is not this one. The tests of the program do it with the real `git` on one computer.
