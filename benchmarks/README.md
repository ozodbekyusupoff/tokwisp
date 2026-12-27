# Agent benchmark

Does TokWisp save tokens in real work, and does the agent still solve the task? A compression ratio cannot answer that: an agent that misses a line may need extra steps and cost more in the end. So this benchmark lets Claude Code solve 30 tasks from start to finish, with and without a token saver, and grades each result with tests the agent never sees.

`tokwisp benchmark` is a different thing: it measures compression alone on the recorded outputs in `fixtures/`, without a model.

## Commands

You need Node 24, Python 3.12, Cargo, git and Claude Code. The runner was written for macOS and Claude Code 2.1.280.

```sh
npm ci --prefix benchmarks/tasks/toolchain       # once: the TypeScript compiler for the TypeScript tasks
python3.12 benchmarks/tasks/validate.py          # checks all graders, no model, about a minute
python3.12 benchmarks/agent/test_agent.py        # tests the runner against a fake API, no model

cargo build --release
python3.12 benchmarks/agent/test_live.py         # what Claude Code really sends to the model with TokWisp's hooks, no model
python3.12 benchmarks/agent/run.py --dry-run     # how many runs there would be
python3.12 benchmarks/agent/run.py               # THE REAL THING: uses up model usage
python3.12 benchmarks/agent/report.py            # table, and benchmarks/results/agent.json
```

Useful options of `run.py`: `--arms none,tokwisp-auto`, `--only js-csv-import,log-ci-failure`, `--runs 3` (repetitions), `--jobs 3` (at the same time), `--model`, `--effort`, `--timeout`, `--max-usd` (per run), `--keep DIR` (complete event streams).

### What a real run spends

All arms with one repetition are 210 runs. They count against the usage of the account that `claude` is logged in to.

- When the usage limit is reached, the runner stops, says when it resets, and does not record the runs that were cut off. The same command continues later: finished runs are in `benchmarks/agent/work/runs.jsonl` and are skipped. If the plugin or the TokWisp program was changed in the meantime, the runner refuses to add to that file, because the results would be a mix of two versions.
- It also stops when Claude Code reports that paid extra usage has started. A stop or Ctrl-C ends all runs in hand at once.
- `ANTHROPIC_*` variables are removed, so an API key in your shell is not billed by accident. `--api-key` keeps them.

## Arms

| Arm | What is loaded |
|---|---|
| `none` | Claude Code alone |
| `ponytail` | The [ponytail](https://github.com/DietrichGebert/ponytail) plugin, copied from the local plugin cache, in its default mode `full` |
| `tokwisp-safe`, `-balanced`, `-aggressive`, `-extreme`, `-auto` | The plugin in `integrations/claude-code` with the release binary, that mode and otherwise default settings |

One default matters here. Claude Code lets a plugin shorten the output of a command that succeeded, but not of one that **failed**. The only way to shorten those is to run the command through `tokwisp run`, and that is off by default (`wrap = never`), because a rule that forbids a command on Claude Code's command line (`--disallowedTools`) or from a server does not see it any more once it is rewritten. So in all arms failed test runs and builds reach the agent in full: nobody shortens them. With `wrap = auto` nothing would change here, because it rewrites in the permission modes `auto` and `bypassPermissions` only and the benchmark uses `acceptEdits`. To measure what wrapping does, use `always` and a file of its own:

```sh
python3.12 benchmarks/agent/run.py --tokwisp-config '{"wrap": "always"}' --out benchmarks/agent/work/wrap.jsonl
python3.12 benchmarks/agent/report.py --runs benchmarks/agent/work/wrap.jsonl --out benchmarks/results/agent-wrap.json
```

## How a run works

1. The task's repository is created in an empty temporary folder with one git commit.
2. `claude -p` gets the prompt. All arms use the same model, flags, tools and limits. The arms differ only in `--plugin-dir`, and for TokWisp in its environment variables and MCP server.
3. A copy of the finished folder is graded. Hidden tests are added to the copy only.

What keeps the arms comparable:

- **Nothing personal is loaded.** `--setting-sources project,local` leaves out user settings, hooks, skills and plugins, `--strict-mcp-config` leaves out MCP servers, and CLAUDE.md files and memory are off. The first event of every run lists what was loaded; anything unexpected stops the benchmark. `CLAUDE_CONFIG_DIR` is not changed, because on macOS the login belongs to that folder.
- **The agent stays in its folder.** The tools are Bash, Read, Edit, Write, Glob, Grep, Agent and Skill. Claude Code's sandbox lets the shell write only in the task folder and in caches made for the run. It has no network and cannot read the home folder, this benchmark or the folders of other runs. The file tools are refused everywhere outside the folder of the run.
- **The prompt cache is fair.** The arms of a task run close together in a changing order. Before the first measured run, each arm sends one tiny prompt that fills its cache. Folder names are used again, so that the fixed part of the prompt stays the same.

## Tasks

30 small repositories, written for this benchmark. Each is one file in `tasks/cases`, larger ones are generated by `tasks/special.py` with fixed random seeds.

| Kind | Tasks |
|---|---|
| Bug fixes | `js-refund-cents`, `js-session-cache`, `js-csv-import`, `rs-operator-order` |
| Python debugging | `py-shared-default`, `py-day-boundary`, `py-empty-averages` |
| TypeScript type errors | `ts-user-shape`, `ts-typed-events` |
| Rust compile errors | `rs-compile-errors`, `rs-trait-change` |
| Features | `js-http-retry`, `py-log-filter`, `py-sqlite-column`, `ts-refund-entry` |
| Refactoring and multi-file edits | `js-callbacks-to-async`, `py-merge-exporters`, `js-notify-signature` |
| Performance | `py-slow-matching` |
| Writing tests | `js-write-tests`, `py-write-tests` |
| Documentation | `js-cli-docs` |
| Dependency installation | `js-peer-conflict`, `py-pin-conflict` |
| Large repositories (several hundred files) | `large-tax-zone`, `large-partner-limit` |
| Logs (6,000 and 11,000 lines) | `log-lock-incident`, `log-ci-failure` |
| Many changes in one long file | `js-shipping-rules` |
| One session with eight requests | `py-long-session` |

Several projects print a lot, the way real ones do: hundreds of passing tests, the same compiler warnings again and again, a resolver report. Most of the others print little, and there a token saver can only lose.

### Grading

`pass` means that every check passed. Checks that start with `goal` test what was asked for, `keep` checks test behaviour that worked before, and `own tests` is the project's own test command. A failed `keep` check is a **regression**. Written tests are graded by faults: they have to pass on the real code and notice nearly all of the small mistakes that are put into it.

`validate.py` proves for every task that the reference solution passes and that the untouched repository fails without counting as a regression. For 13 tasks it also proves that a tempting wrong answer fails, and for 4 that a second right answer passes.

## Numbers

- Tokens and cost come from Claude Code's final report and include subagents. The cost is its **API-equivalent estimate**, not what a subscription costs. A run that is ended by the time limit has no report. It counts as failed and its time counts, but its cost, tokens, turns and tool calls stay out of all medians, totals and comparisons, because they are low only because the run was cut off. `timed_out` and the table say how often that happened. `runs[]` has its tokens, added up from the messages, as a lower bound.
- Repetitions of a task are averaged first. Then each arm is compared with `none` on the same tasks: the change of the total, the change of the median task, and in how many tasks it was lower or higher.
- The 95% intervals are bootstrapped over tasks (10,000 draws, fixed seed). If an interval includes 0, this benchmark does not show a difference.
- Every task in which an arm cost more, used more tokens or was solved less often is listed under `losses`.

## Limits

- 30 tasks and one model say something about tasks like these, not about all work.
- With one repetition, a single task's numbers are mostly noise. Read the totals and the intervals, not single tasks.
- The tasks were written by the authors of TokWisp. They are public, so check them.
- Fewer tools are loaded than in a normal session, which makes the fixed prompt shorter and percentages a little larger than in daily use.
- The ponytail plugin mainly aims at less code, not at shorter tool output. Its numbers here say nothing about that aim.
- Ponytail notes its mode in `~/.claude/.ponytail-active`, as it does in every session.
- Graders run code that an agent wrote. On macOS they do it without network and with write access to the graded copy only; on other systems there is no such protection.

## results/agent.json

`report.py` writes one object:

| Field | Meaning |
|---|---|
| `kind`, `schema` | `"agent"`, `1` |
| `generated` | Day of the last run, UTC |
| `model`, `effort`, `claude_code` | Lists; more than one entry means the runs were mixed |
| `tokwisp_config` | Settings that differed from TokWisp's defaults, besides the mode |
| `cost_label` | How to name the cost wherever it is shown |
| `arms[]` | `id`, `plugin_version`, `runs`, `tasks`, `passed`, `pass_rate` (0 to 1), `regressions`, `timed_out`, `over_budget`, `runs_without_cost`, `cost_per_solved_usd`, `metrics`, `versus_none`, `tokwisp`. `cost_per_solved_usd` is `null` when a run has no cost |
| `arms[].metrics` | For `cost_usd`, `context_tokens` (input + cache read + cache write), `output_tokens`, `input_tokens`, `cache_read_tokens`, `cache_write_tokens`, `turns`, `tool_calls`, `seconds`: `median`, `q1`, `q3`, `min`, `max`, `sum` |
| `arms[].versus_none` | `null` for `none`. `tasks`; `pass_rate` with `change_points` and `ci95`; and for `cost_usd`, `context_tokens`, `output_tokens`, `turns`, `tool_calls`, `seconds`: `pairs`, `total_change_percent`, `total_ci95`, `median_change_percent`, `median_ci95`, `lower`, `higher`. Negative is less than `none` |
| `arms[].tokwisp` | TokWisp's own count (`tw stats`), added up: `events`, `original`, `optimized`, `overhead`, `net`, `expansions`, `runs`, `runs_with_error`. `null` for the other arms |
| `tasks[]` | `task`, `category`, and per arm `runs`, `passed`, `cost_usd`, `context_tokens`, `turns`, `seconds` (means, `null` when no run was finished) |
| `losses[]` | `arm`, `task`, `metric` (`cost_usd`, `context_tokens` or `pass`), `change_percent` |
| `runs[]` | Every single run as it was recorded, with the reasons of failed checks. `build` is a fingerprint of the plugin and the program |

The file exists only after a real run. No results are included that were not measured.
