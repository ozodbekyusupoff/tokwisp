# Failing tests, builds and long logs

Run the smallest thing that shows the failure, then the full check once at the end.

Save, then look, and keep the exit code:

```sh
log=$(mktemp); npm test >"$log" 2>&1; code=$?
echo "exit $code, $(wc -l <"$log") lines, $log"
grep -nE -i 'error|fail|panic|exception|warning' "$log" | head -40; tail -n 20 "$log"
```

If `head` cut the matches, say so to yourself and look further before you conclude anything.

| Tool | Quieter form |
|---|---|
| cargo | `cargo test -q`, `cargo build -q` |
| pytest | `pytest -q --tb=short`, one test: `pytest path::name` |
| jest | `--silent --reporters=summary`; failures stay visible |
| vitest | `--reporter=dot` |
| go | `go test ./...` (without `-v`), one test: `-run '^Name$'` |
| tsc | `tsc --noEmit --pretty false` |
| npm | `npm ci --no-progress --loglevel=warn` |
| docker | `docker build -q`, `docker logs --tail 100` |
| git | `git status -sb`, `git diff --stat`, then `git diff -- path` |

Read the first error before the last: later ones are often its result. Read the frames that point into the project's own code. In a repeated error, one full example and a count are enough.

Change one thing at a time. If two attempts fail, stop editing and check the assumption both of them shared.
