# Changes over many files

1. List every place first: definition, callers, tests, fixtures, config, docs. One search, one list.
2. Read the parts you will change, together.
3. Make the edits. Use the edit tool with only as much surrounding text as makes the match unique. For the same mechanical change in many files use one script, then look at `git diff --stat` and one or two of the diffs.
4. Run the check once, after the last edit.

Do not rewrite a whole file to change a few lines, reformat lines that you do not change, or print the file to confirm an edit that the tool already confirmed.

An exact-match edit needs the exact text. If you saw only an outline or a shortened view of that part, read the real lines first.
