---
title: Benchmarks
description: How TokWisp is measured, what the numbers mean, and which results exist.
order: 18
---

There are two different questions, and they need two different measurements.

| Question | Measurement | Cost |
|---|---|---|
| How much shorter does a tool result get, and does it keep the facts? | Compression benchmark, offline | Free |
| Does the agent still solve the task, and is the whole task cheaper? | Agent benchmark with Claude Code | Uses your plan or API budget |

A good answer to the first question does not prove the second. If a short result leads to one more step, that step reads the whole conversation again.

## Status of the results

**Agent benchmark: pending.** No result has been published yet, so this project makes no claim about the cost of complete tasks. When there are results, they will be in `benchmarks/results` in the repository and on the website, including the tasks where TokWisp was worse.

**Compression benchmark:** run it on your computer. It uses the files that are built into the program and gives the same token counts on every machine.

```sh
tokwisp benchmark
```

## Compression benchmark

- **Input:** outputs of common tools: tests, builds, installs, linters, git, JSON, logs, listings. `benchmarks/fixtures.json` says for each one which command made it, its exit code, and whether it was captured from a real run or reproduced from the format of the tool.
- **Counting:** exact `o200k_base` tokens, with the marker line included. Claude uses another tokenizer that is not public, so its counts differ.
- **Facts:** each file has a list of strings that must survive, such as the failed test and its line. An exclamation mark in the table means that at least one was lost, and the command then exits with 1.
- **Time:** the median of the compression alone, without the start of the program.

The total over all files is dominated by a few very long logs. The median per file is closer to what you see on a normal day. Many outputs do not get shorter at all, and that is correct: there was nothing to leave out.

Use your own files:

```sh
tokwisp benchmark --fixtures my-fixtures
```

The folder needs a `fixtures.json` that lists the files:

```json
[
  {
    "id": "my-test",
    "file": "my-test.txt",
    "command": "npm test",
    "exit_code": 1,
    "must_keep": ["expected 1, got 2"]
  }
]
```

## Agent benchmark

- **Tasks:** 30 small programming tasks. Each has hidden tests that the agent does not see. They decide whether the task is solved.
- **Arms:** Claude Code without any token saver (`none`), with Ponytail, an existing tool, and with TokWisp in each mode.
- **Isolation:** every run starts in a fresh folder, without personal settings, memory or network for commands.
- **Numbers:** cost, context tokens, output tokens, turns, tool calls and time, as reported by Claude Code. Cost is an API-equivalent estimate.
- **Comparison:** the same tasks in both arms, with a 95% bootstrap interval over tasks. An interval that includes zero means that no difference was shown.
- **Losses:** every task that cost more or was solved less often is listed.

To see the plan without using a model (build the program with `cargo build --release` first; leave out `--arms` to include every arm, which needs the Ponytail plugin):

```sh
python3.12 benchmarks/agent/run.py --dry-run --arms none,tokwisp-auto
```

Without `--dry-run` this **uses your Claude plan or API budget**. The complete method, the task list and the setup are in [benchmarks/README.md](https://github.com/ozodbekyusupoff/tokwisp/blob/main/benchmarks/README.md).

## Limits

- Small tasks do not show what happens in long sessions, where a shorter result is saved again on each turn.
- The results hold for the listed model and version of Claude Code only.
- The benchmark is made by the authors of TokWisp. Everything needed to repeat it is in the repository.

## Your own numbers

`tokwisp stats` measures your real work. It counts the difference between the original and the short result, minus everything TokWisp added. It cannot know what the agent would have done without TokWisp.
