# Skill

```sh
npx skills add ozodbekyusupoff/tokwisp
```

`npx skills` is a separate program that sends anonymous usage data to its maker; `DISABLE_TELEMETRY=1` turns that off. You can also copy the folder `tokwisp` into the skills folder of your agent.

The skill works without the TokWisp program: it is a set of short working rules. The Claude Code and Codex plugins already contain it, so do not install it twice.

## What it costs

Counted with the `o200k_base` tokenizer. Claude and other models count somewhat differently.

| Part | Loaded | Tokens |
|---|---|---|
| name and description | every session | 44 |
| `SKILL.md` body | when the skill is used | 419 |
| `references/editing.md` | when the task needs it | 170 |
| `references/exploration.md` | when the task needs it | 258 |
| `references/communication.md` | when the task needs it | 269 |
| `references/with-engine.md` | when the task needs it | 375 |
| `references/debugging.md` | when the task needs it | 376 |

This is overhead, not a promise of savings: the effect of the rules depends on the model and the task. Measured results of the whole product are in [benchmarks](../benchmarks).
