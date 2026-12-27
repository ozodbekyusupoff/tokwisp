# Exploring an unknown code base

1. Get the shape: `git ls-files | sed 's|/[^/]*$||' | sort | uniq -c | sort -rn | head -30`, then the manifest (`package.json`, `Cargo.toml`, `pyproject.toml`, `go.mod`).
2. Find the entry for the task with a word the user would see: a route, an error message, a label, a command name. `git grep -n "text"` skips ignored and generated files.
3. List matches before reading them: `git grep -c "name"` shows where they concentrate, `git grep -n "name" -- '*.ts'` shows the lines.
4. Read the definition with some lines around it, then its callers. Stop when you can name every place the change must reach.

Keep out of context: lock files, generated code, minified bundles, snapshots, vendored folders, binary data. Ask them a question with `grep`, `jq` or `wc` instead of printing them.

If a search returns more than about 50 lines, narrow it by folder, file type or a longer phrase. Do not cut it with `head` and assume that you saw everything.
