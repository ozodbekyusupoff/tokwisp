# Token optimizers: competitor research for TokWisp

Date: 2026-12-27. Sources: GitHub API, raw repo files, issue threads, official Claude Code docs. No code was copied and none was read for copying; only docs, READMEs and issues were used.

How to read this file
- Every factual claim carries a URL. `UNCONFIRMED` = could not be confirmed from a primary source.
- `[vendor]` = measured by the project itself. `[indep]` = measured by someone else. `[secondary]` = seen only as a search summary or quoted in another page.
- `[derived]` = our own conclusion or arithmetic, not a sourced fact.
- Issue state is as of today. "closed" often means fixed, sometimes "not planned" or stale. Issue reports are user claims unless a maintainer confirmed them.
- Stars are from the GitHub API today; they show reach, not quality.

## 0. The five findings that matter most

1. **Bytes removed is not money saved.** Independent and vendor-run A/Bs of tool-output compression mostly land at "no detectable change", some at "costs more".
   - RTK's own reproduction: two sweeps labelled cost-neutral (pooled -2.6%, p=0.89; pooled -4.8%, p=0.305), and an estimated ceiling of ~3-4% of the bill. https://www.rtk-ai.app/blog/rtk-on-skillsbench/ [vendor]
   - context-mode's own paired test: v1 +34.6% and v2 +2.2% cost against no plugin on six short tasks. https://github.com/mksglu/context-mode/blob/main/bench/evidence/comparison/README.md [vendor]
   - tokbench pilot: all three tested products billed more than native (rtk +27%, headroom +43%, lean-ctx +38%/+59%), N=1. https://github.com/Entelligentsia/tokbench [indep]
2. **Extra turns are the main way savings die.** A lossy result makes the agent run something again, and each turn re-reads the whole context. RTK maintainers name additional API turns as the risk: https://github.com/rtk-ai/rtk/issues/3157 . headroom had the lowest tokens per turn but the most turns (median 199 vs 163): https://github.com/headroomlabs-ai/headroom/issues/645
3. **Every vendor meter overstates.** Baselines are chosen that the agent would never have paid. Worst case reported: 2.1M tokens claimed vs ~195 real. https://github.com/rtk-ai/rtk/issues/2805
4. **Correctness bugs cluster in four places:** exit codes, failure text, permission rules, and rewriting of cached prefixes (section 4).
5. **The closest rival in design is not RTK, it is `sqz`** (Rust, Apache-2.0, 687 stars): fact-recall gate, byte-exact recovery, net-win gate and a "regret" metric already exist there. TokWisp cannot claim those ideas as new. https://github.com/ojuschugh1/sqz/blob/main/docs/quality-benchmark.md

## 1. Summary table

Mechanism classes: **PRE** = changes what enters the model. **WIRE** = PRE through an API proxy. **INSTR** = instructions only. **RETR** = retrieval, replaces reads. **METER** = display only. **CACHE** = skips the call.

| Tool | Licence | Stars | Latest | Class |
|---|---|---:|---|---|
| Ponytail `DietrichGebert/ponytail` | MIT | 220k | v5.4.0, 2026-12-12 | INSTR (+ METER band) |
| Caveman `JuliusBrussee/caveman` | Apache-2.0 | 129k | v5.1.0 | INSTR + WIRE + scripts |
| RTK `rtk-ai/rtk` | Apache-2.0 core, **BUSL-1.1** `engine/` and `proxy/` | 91k | v1.4.0, 2026-12-16 | PRE (shell), optional WIRE |
| headroom `headroomlabs-ai/headroom` (was `chopratejas/headroom`) | Apache-2.0 | 83k | v0.46.0, 2026-12-09 | WIRE, library, MCP |
| CodeGraph `colbymchenry/codegraph` | MIT | 81k | active | RETR (graph) |
| Aider repo map | Apache-2.0 | 51k | v0.86.0, 2025-08-09 | RETR (ranked map, in-process) |
| context-mode `mksglu/context-mode` | **Elastic-2.0** | 45k | v2.2.25, 2026-12-25 | PRE (hooks) + MCP sandbox + FTS5 |
| code-review-graph `tirth8205/...` | MIT | 33k | active | RETR (graph) |
| Serena `oraios/serena` | **GPL-3.0-or-later** app, MIT SolidLSP | 33k | v2.1.0, 2026-10-19 | RETR + symbolic edit (LSP) |
| Repomix `yamadashy/repomix` | MIT | 30k | v1.19.0, 2026-11-08 | packer, optional tree-sitter skeleton |
| claude-context `zilliztech/claude-context` | MIT | 13k | no GitHub release | RETR (embeddings) |
| GPTCache `zilliztech/GPTCache` | MIT | 8k | 0.1.44, 2024-08-01 | CACHE |
| pxpipe `teamchong/pxpipe` | MIT | 8k | active | WIRE (text rendered as images) |
| LLMLingua `microsoft/LLMLingua` | MIT | 7k | v0.2.2, 2024-04-09 | PRE (small model drops tokens) |
| lean-ctx `yvgude/lean-ctx` | Apache-2.0 | 4k | active | PRE + MCP |
| sqz `ojuschugh1/sqz` | Apache-2.0 | 687 | active to 2026-11 | PRE + MCP proxy |
| context-guru `rossoctl/context-guru` | Apache-2.0 | 79 | active | WIRE, cache-first |

Sources: `https://api.github.com/repos/<owner>/<repo>`, `/releases/latest`. Licence texts: https://github.com/rtk-ai/rtk/blob/develop/engine/LICENSE , https://github.com/mksglu/context-mode/blob/main/LICENSE , https://github.com/oraios/serena/blob/main/LICENSE

**Licence rules for an MIT project** [derived, not legal advice]
- context-mode (Elastic-2.0), Serena app (GPL-3.0+, since v2; last MIT release v1.7.0) and RTK `engine/`/`proxy/` (BUSL-1.1, Change Date 2030-09-09): do not read source while implementing the same feature, do not port.
- Apache-2.0 projects: ideas are free, copying needs notices. We do not copy.
- jcodemunch-mcp (2.9k stars) reports no standard licence (`NOASSERTION`): treat as closed. https://github.com/jgravelle/jcodemunch-mcp

## 2. Tool by tool

### 2.1 Ponytail (instruction-only)
- **Mechanism:** one prompt, `skills/ponytail/SKILL.md`; compact form `AGENTS.md`. Loaded by lifecycle hooks in Claude Code and Codex. It makes the agent write less code; it compresses nothing. Optional config `~/.config/ponytail/config.json`, env `PONYTAIL_DEFAULT_MODE`. https://github.com/DietrichGebert/ponytail
- **Published numbers** [vendor], Opus 5.5, Claude Code 2.1.288, 39 tasks x 5 runs x 3 arms = 585 sessions, geometric mean of per-task median ratios, 95% bootstrap CI: code -53%, output tokens -45% [-54..-35], **cost -26% [-36..-16]**, time -41%, turns -22%, cheaper on 30 of 38 tasks. Hidden checks: 87/90 vs 86/90. https://github.com/DietrichGebert/ponytail/blob/main/benchmarks/results/2026-10-07-agentic.md
- **Limits stated there:** Bash disabled in every arm; Claude Code only. On small surgical tasks several rows cost more than no skill (`auth-token` $0.105 vs $0.081).
- **Independent:** 24 tasks x 4 levels x 5 reps = 480 builds: ~44% less code, no loss in correctness or security, but a **robustness cost on 5 of 24 tasks** with unstated edge cases. https://github.com/DietrichGebert/ponytail/issues/236
- JetBrains reportedly found a statistically solid cost saving about a quarter to a half of the advertised one [secondary]; page returned 403 to our fetch: https://blog.jetbrains.com/ai/2026/07/ponytail-skill-claude-tested/
- **Criticism:** the first benchmark compared against a chatty bare model. A one-line "one example" system prompt cut baseline from 108 to 16 LOC vs 8.25 for the skill. The owner conceded and rebuilt it. https://github.com/DietrichGebert/ponytail/issues/126
- **Bug worth noting:** its UI band's `tool.call` hook turns off Claude Code's Code Mode even when hidden (open). https://github.com/DietrichGebert/ponytail/issues/1433
- **Gap:** no input-side saving, no evidence layer for tool output.

### 2.2 RTK (Rust Token Killer)
- **Mechanism:** PreToolUse hook rewrites `git status` to `rtk git status`; `rtk` runs the command, filters, passes the exit code. 100+ commands. Built-in Read/Grep/Glob bypass it unless a pipeline is installed. Token estimate is `bytes / 4`, no tokenizer. https://github.com/rtk-ai/rtk , https://github.com/rtk-ai/rtk/blob/develop/docs/guide/resources/savings-explained.md
- **Recovery:** full output is stored on failure or when a list is trimmed; the hint is `[full output: rtk recall 36365b69eda6c4f1]`. Flags `--full | --from N | --lines N | --grep PAT`. Defaults: sqlite, 10 MiB per entry, 200 entries FIFO, 30 days. https://github.com/rtk-ai/rtk/blob/develop/docs/guide/getting-started/configuration.md
- **Claim history:** the README formerly said "60-90% LLM token consumption"; it now says up to 90% less *command output* and states that this is not 90% of cost. Corrected after #3157.
- **Measurements**
  - [vendor] on the 86-task SkillsBench set RTK rewrote 33% of Bash calls = 20% of tool-output characters; ceiling ~3% of the bill. Bash output is ~3% of the bill on general tasks, 5-6% on dev tasks. Same-task variation ~22%. https://www.rtk-ai.app/blog/rtk-on-skillsbench/
  - [indep, quoted] JetBrains: +7.6% cost at low effort (p=0.004), 0% at high effort, quality unchanged. https://github.com/rtk-ai/rtk/issues/3157 . RTK's reply calls that figure fragile (single pairs).
  - [indep] rtk 1.2.0, 6 runs per arm: $0.0675 vs $0.0673. Turn count moved cost far more than output size. Same thread.
  - [indep] addressable share only ~2.5% of billed input; 74.7% compression on what it touched. https://github.com/rtk-ai/rtk/issues/2292
  - Best listed pipeline (delegating reads to a cheaper model): -20.2% total cost, author's benchmark. https://www.rtk-ai.app/pipelines/
- **Bugs and criticism**
  | Failure | Issue |
  |---|---|
  | Hard failure shown as benign: pytest collection error becomes `No tests collected` (open) | https://github.com/rtk-ai/rtk/issues/2317 |
  | Clippy error text hidden, summary only | https://github.com/rtk-ai/rtk/issues/602 |
  | Lists capped silently (15 modified files shown of 20, then committed); request for a lossless mode (open) | https://github.com/rtk-ai/rtk/issues/1313 |
  | Piped/redirected stdout corrupted (`curl x.tgz \| tar`) | https://github.com/rtk-ai/rtk/issues/1282 , https://github.com/rtk-ai/rtk/issues/1087 |
  | `;;` rewritten to `; ;`, breaks every `case` | https://github.com/rtk-ai/rtk/issues/3197 |
  | `find` on a file: empty output with exit 0 (open) | https://github.com/rtk-ai/rtk/issues/2995 |
  | `rtk read -n` numbers surviving lines 1..N, so "edit line 5" hits another line (open) | https://github.com/rtk-ai/rtk/issues/3427 |
  | "Raw" bypass still truncated errors | https://github.com/rtk-ai/rtk/issues/3500 |
  | Deny rules skipped because the hook returned `allow` | https://github.com/rtk-ai/rtk/issues/260 |
  | Unparseable settings.json drops deny rules instead of failing closed (open) | https://github.com/rtk-ai/rtk/issues/4282 |
  | Rewrites cause an extra auto-mode classifier request; one user measured 14.7% of a day's bill (open) | https://github.com/rtk-ai/rtk/issues/4627 |
  | Output cut to just under the harness's own threshold, so 3.5x more reached the model (open) | https://github.com/rtk-ai/rtk/issues/3703 |
  | Meter credits RTK for the agent's own `head`/`tail` (open) | https://github.com/rtk-ai/rtk/issues/2805 |
  | `npm run lint` forced to another linter on Biome projects (open) | https://github.com/rtk-ai/rtk/issues/1489 |
- **Gap:** honest net accounting, lossless default, native-tool coverage outside Claude Code, uncovered scripts (`node x.cjs`).

### 2.3 context-mode
- **Mechanism:** hooks deny or replace large Read/WebFetch/Bash results; MCP tools `ctx_execute`, `ctx_batch`, `ctx_index`, `ctx_search`, `ctx_resume`; storage in `context.db` with SQLite FTS5. No telemetry. A paid hosted gateway exists. https://github.com/mksglu/context-mode
- **Headline** [vendor]: 99.4% fewer output bytes, median over 36 rows with >= 10 KB raw output. Tokens are bytes/4. https://github.com/mksglu/context-mode/blob/main/bench/README.md
- **Cost, same vendor, published openly**
  - 48 pairs, Opus 5.5: v1 **+34.6%**, v2 **+2.2%**; paid gateway -24.5% (88 pairs). Comparison README linked in section 0.
  - README "Try it" prompts, 20 pairs: v1 +33.1% (17/20 pass), v2 +15.5% (18/20), direct 20/20. Of 13 checked README numbers 2 hold. https://github.com/mksglu/context-mode/blob/main/bench/evidence/try-it/README.md
  - Key reason in that file: the direct arm never dumped the raw data, the model filtered it itself. "Raw 7.5 MB" was really 1.7 KB seen.
  - Offline replay of 821 real sessions / 23,203 calls: only **6.8%** of bytes saved. 0.2% in the 1-16 KB buckets, 46.5% in 16-64 KB. Only 184 calls were 16-64 KB. https://github.com/mksglu/context-mode/blob/main/bench/evidence/README.md
  - Fixed overhead ~2,000 tokens per session for v2, ~6,300 for v1 (schemas + hooks). Same file.
- **Bugs and criticism**
  - Sandbox bypassed user deny rules for non-shell languages (fixed). https://github.com/mksglu/context-mode/issues/1433
  - Pointer offered only relevance search, no line-by-line re-read. https://github.com/mksglu/context-mode/issues/1439
  - Head of output dropped, including the tool's own paging id; 3 wasted rounds. Closed as not planned. https://github.com/mksglu/context-mode/issues/1569
  - Subagents without `ctx_*` tools were still denied WebFetch/curl. https://github.com/mksglu/context-mode/issues/1311
  - Injected block made the auto-mode classifier refuse ~40% of subagent spawns. https://github.com/mksglu/context-mode/issues/967
  - Stats: this chat (2.7 MB) larger than all-time total (868 KB); 100% saved with zero calls. https://github.com/mksglu/context-mode/issues/950
- **First-hand observation (this research session, plugin 2.2.21 installed):** 7-14 KB file reads without an explicit `limit` came back as a single best-matching line; the same reads had to be repeated with `limit`. Roughly ten calls were repeated. One session, not a benchmark, but it is the re-run failure in its pure form.
- **Gap:** small and mid-size results (over 99% of calls in its own replay are under 16 KB) get almost nothing; replacement is relevance-based, not structure-based.

### 2.4 headroom
- **Mechanism:** local proxy / library / MCP. ContentRouter picks SmartCrusher (JSON), CodeCompressor (AST) or Kompress-v2 (ML text). CCR stores originals; tools `headroom_compress`, `headroom_retrieve`, `headroom_stats`. https://github.com/headroomlabs-ai/headroom
- **Published** [vendor], seeded and offline: 21% code search, 57% SRE, 42% exploration, 30% issue triage. Accuracy N=100 per set. An older table (92/92/73/47%) had no reproducible source: https://github.com/headroomlabs-ai/headroom/issues/2593
- **Independent:** 5-10% per-request compression that reconciled with the provider bill, yet runs were not cheaper; +0.9 s per turn. https://github.com/headroomlabs-ai/headroom/issues/645 . Another user: 43,547 of 78.9M tokens saved (0.055%), p90 1.6 s and max 24 s added (open). https://github.com/headroomlabs-ai/headroom/issues/5105
- **Its own limits page is good:** code mostly passes through on purpose, because it was fetched to be worked on. https://github.com/headroomlabs-ai/headroom/blob/main/wiki/LIMITATIONS.md
- **Bugs**
  - Prompt cache defeated in both modes, 2-7x cost, while its meter said 0.00% saved (closed). https://github.com/headroomlabs-ai/headroom/issues/2438
  - Re-serialising the request broke signed thinking blocks -> API 400. https://github.com/headroomlabs-ai/headroom/issues/2251
  - Whole lines dropped, marker `[122 items compressed to 27 ...]` for 5 lines; the reader could not tell "removed" from "absent". https://github.com/headroomlabs-ai/headroom/issues/2586
  - ML compressor removed `if`, `=>` and `[` from changed diff lines (open). https://github.com/headroomlabs-ai/headroom/issues/5050
  - 30-minute TTL expired originals mid-session. https://github.com/headroomlabs-ai/headroom/issues/2616
  - Marker shown to a client that has no retrieve tool = permanent loss. https://github.com/headroomlabs-ai/headroom/issues/3544
- **Gap:** heavy install and proxy risk. TokWisp should not sit on the wire in v0.x [derived].

### 2.5 Caveman (128k stars, not in the brief but the category leader by reach)
- **Mechanism:** terse-output skill, plus since 4.x/5.x a local proxy ("Read less", 3.6 MB local model `trim-2`), reusable scripts ("Blocks") and model routing ("Auto", needs an account). CLI sends usage stats by default. https://github.com/JuliusBrussee/caveman
- **Published** [vendor]: 42.9% cheaper sessions with only 16.3% fewer input tokens, because cache writes fell 57.2%; 32 tasks, **n=1 per task**, Sonnet 5.5.
- **Honest page:** the skill cuts output only 3% beyond a plain `Answer concisely.` (n=10). Outside runs: output -44.1% but total cost +0.06% (300 runs per arm); another user found output was 0.3% of all tokens over 662 sessions. https://github.com/JuliusBrussee/caveman/blob/main/docs/HONEST-NUMBERS.md
- **Independent:** -3% cost (90% range -12..+2), 12 tasks x 3. https://github.com/JuliusBrussee/caveman/issues/1323
- **Bugs:** proxy rewrites and cache misses in one 182-call subagent run, 2.67M cache-write tokens; the reporter ties two of the nine rewrites to caveman (open): https://github.com/JuliusBrussee/caveman/issues/1685 . Setting `ENABLE_TOOL_SEARCH=auto` replaced a better default and cost ~2.5x in SDK hosts: https://github.com/JuliusBrussee/caveman/issues/1361 . Compress script deleted the source file on an encoding error, no backup: https://github.com/JuliusBrussee/caveman/issues/808
- **Lesson:** cache *writes* of fresh tool output are the lever, and "be terse" is already the baseline.

### 2.6 sqz (closest design rival)
- **Mechanism:** hook pipes output through `sqz compress`; per-command formatters; session dedup (`§ref:HASH§`, ~13 tokens; line-range refs for partial re-reads); `sqz expand HASH`; MCP proxy. Secrets, tracebacks and source code pass through. https://github.com/ojuschugh1/sqz
- **Published** [vendor]: 24.7% average over 3,003 real compressions. 25 fixtures: 51.5% reduction, 359/359 facts kept, byte-exact recovery. 16-token net-win gate. Regret signals: identical re-run within 120 s, and ref expansions. Task success and session cost are explicitly *not* measured. Quality page linked in section 0.
- **Bugs:** `cmd | sqz compress` always exited 0 without `pipefail`: https://github.com/ojuschugh1/sqz/issues/39 . `sqz init` appended duplicate hooks: https://github.com/ojuschugh1/sqz/issues/21 . First benchmark run found lost vulnerability counts, lost `file:line`, misparsed `docker ps` columns and mismatched estimators (its quality page).
- **Open question:** does a dedup ref stay valid after compaction or in a subagent, where the model no longer has the first copy? UNCONFIRMED for sqz. TokWisp must solve it (F9).

### 2.7 LLMLingua family
- **Mechanism:** a small LM scores and deletes tokens. LLMLingua (EMNLP 2023) up to 20x; LongLLMLingua (ACL 2024) up to +21.4% RAG quality at 1/4 of the tokens; LLMLingua-2 is a BERT-level token classifier, 3-6x faster. [vendor, papers] https://github.com/microsoft/LLMLingua
- **For agents:** output is ungrammatical and changes literals. The README's own example prints numbers in altered form. Unsafe for code, paths, diffs [derived]. headroom retired its LLMLingua-2 integration (LIMITATIONS page). Last release April 2024.
- **Gap:** none to fill; do not use token deletion.

### 2.8 Retrieval: claude-context, Serena, CodeGraph, code-review-graph
- **claude-context:** embeddings + Milvus/Zilliz. [vendor] -39.4% tokens, -36.3% tool calls, **F1 0.40 in both arms**; 30 SWE-bench Verified tasks x 3, GPT-4o-mini, baseline had only read/grep/edit. https://github.com/zilliztech/claude-context/blob/master/evaluation/README.md . Issues: indexed codebase reported as not indexed (33 comments, open) https://github.com/zilliztech/claude-context/issues/145 ; heavy embedding token use https://github.com/zilliztech/claude-context/issues/165 . Its setup needs an embedding provider and a vector DB.
- **Serena:** LSP or JetBrains backend; symbol search, references, rename, symbolic edits. Evaluation is the agent judging itself; no controlled cost figure. https://github.com/oraios/serena/blob/main/docs/04-evaluation/000_evaluation-intro.md . Issues: stale buffer overwrote disk changes https://github.com/oraios/serena/issues/1013 ; rename silently missed files that were not open (zls, open) https://github.com/oraios/serena/issues/1744 ; orphaned server with extreme RSS under Codex https://github.com/oraios/serena/issues/1367
- **CodeGraph:** local pre-built graph, one `codegraph_explore` call. [vendor] 44% cheaper, 62% fewer tokens, 88% fewer tool calls; 7 repos, one question each, median of 4, Opus 4.8. It also states its answers leave **~80% more context resident** (67k vs 18k on VS Code). https://github.com/colbymchenry/codegraph
- **code-review-graph:** ~63x fewer than reading the *whole* codebase, but **6.65x** against an agent that greps and reads the top 3 files. https://github.com/tirth8205/code-review-graph . Same trick as other meters: the baseline decides the headline.
- **Gap:** cutting *discovery turns* is the largest measured lever in this survey. A small symbol map without a daemon or embeddings is open ground.

### 2.9 Repomix and the aider repo map
- **Repomix:** packs a repo into one file. `--compress` (`output.compress: true`, experimental) keeps signatures via tree-sitter, drops bodies, separator `⋮----`. https://github.com/yamadashy/repomix/blob/main/website/client/src/en/guide/code-compress.md . A pack is one large upload, not an agent-loop optimizer. Issue: `...` converted to `.` even without `--compress` (open) https://github.com/yamadashy/repomix/issues/946
- **Aider repo map:** file graph from definitions and references, graph ranking, trimmed to a budget, `--map-tokens` default 1k; sent with each request. https://github.com/Aider-AI/aider/blob/main/aider/website/docs/repomap.md . No published token A/B found: UNCONFIRMED. Issues: full source instead of signatures (open) https://github.com/Aider-AI/aider/issues/3932 . A map that changes per request sits badly with prefix caching [derived].

### 2.10 Semantic caching (GPTCache)
- **Mechanism:** embeds the query and returns a stored answer above `similarity_threshold` (0.8). https://github.com/zilliztech/GPTCache
- **Fatal for agents:** opposite or changed-number queries score above the threshold (0.9608 for "withhold" vs "administer"; 0.9980 for 3 vs 30), open. https://github.com/zilliztech/GPTCache/issues/694 . Last release August 2024.
- **Decision:** exact-hash reuse only, never similarity.

### 2.11 Others, short
- **lean-ctx:** its own dashboard showed 0 tokens saved in the tokbench pilot, and the run billed +38% to +59%. https://github.com/Entelligentsia/tokbench
- **pxpipe:** renders context as PNG; [vendor] ~59-70% lower bill, but exact-string recall from images is model-dependent and weak on several models. https://github.com/teamchong/pxpipe . Not suitable for exact work.
- **context-guru:** its savings split is a useful prior [vendor]: tool-output trimming ~1%, tool search 2-5%, compaction 5-10%, **cache management 15-20%**. https://github.com/rossoctl/context-guru
- **claude-mem** (124k stars, Apache-2.0): memory across sessions, a different job. https://github.com/thedotmack/claude-mem
- **METER-only tools** (tokenline, retok, optimaizr) show usage and change nothing by themselves. https://github.com/inbrace-tech/tokenline , https://github.com/d-date/retok , https://github.com/blendbunjaku/optimaizr

## 3. Host facts the design must respect (Claude Code)

Source: https://code.claude.com/docs/en/hooks.md and https://code.claude.com/docs/en/tools-reference.md (raw Markdown, read today). Local CLIs: Claude Code 2.1.280, codex-cli 0.147.0. Docs describe versions up to 2.1.314+, so gate features by version.

1. **Bash output, success:** inline up to ~30,000 characters; above that a saved file path plus a 2,000-character preview. **Failure: inline up to ~10,000 characters, above that a head-and-tail excerpt with NO file path.** Exit 1 counts as success only for `grep rg egrep fgrep find diff test [ git diff git grep`. Settings: `BASH_MAX_OUTPUT_LENGTH` (30000, max 150000), `bashOutputMaxChars` (max 128000).
2. **Replacing output works only on success.** `PostToolUse` has `updatedToolOutput`; `PostToolUseFailure` documents only `additionalContext`. Failing builds and tests can be shaped only by wrapping the command before it runs.
3. `updatedToolOutput` must match the tool's shape. For Bash:
```json
{"hookSpecificOutput":{"hookEventName":"PostToolUse",
  "updatedToolOutput":{"stdout":"...","stderr":"","interrupted":false,"isImage":false}}}
```
4. `PreToolUse.updatedInput` replaces the **entire** input object: copy unchanged fields such as `description`, `timeout`. Permission rules are evaluated against the input the hook returns, so a user rule `Bash(git status)` no longer matches `tw run -- git status`.
5. In auto mode, `updatedInput` without `permissionDecision` can be denied with `a hook changed this call's input after auto mode reviewed it`. Never "fix" this by returning `allow` (RTK #260).
6. `PostToolUseFailure` input: `tool_name`, `tool_input`, `tool_use_id`, `error` (first line `Exit code N`), `is_interrupt`, `duration_ms`.
7. **Other agents:** RTK's coverage table says output replacement is possible on 8 of 20 agents; Codex, Gemini CLI, Trae and VS Code Copilot cannot, Cursor only for MCP. On Codex a rewrite is honoured only with explicit `allow`. https://github.com/rtk-ai/rtk/blob/develop/docs/guide/resources/agent-coverage.md . Third-party statement; verify in the Codex notes before relying on it.

## 4. Failure modes TokWisp must avoid

Each has a seen-in reference and a test that must exist before release.

| # | Failure | Seen in | Required behaviour / test |
|---|---|---|---|
| F1 | Exit code lost through a pipe | sqz #39 | `tw` spawns the child itself. Test 0, 1, 42, signal (128+n), spawn error (127) |
| F2 | Failure summarised as benign | rtk #2317 | Non-zero exit: never print a success-like summary. Unknown shape -> raw. Test pytest collection error, compile error, empty stderr |
| F3 | Error lines, `file:line` or totals dropped | rtk #602, sqz page | Fact-recall fixtures gate CI at 100% |
| F4 | Silent caps | rtk #1313, headroom #2586 | Every omission has an in-place marker in source units: `[tw: lines 41-388 omitted (348), tw show ab12 -r 41:388]` |
| F5 | Wrong line numbers | rtk #3427 | Always print original line numbers; markers are never numbered |
| F6 | Bytes for another program altered | rtk #1282, #1087 | Do not touch pipes, redirects, `$(...)`, heredocs, binary data |
| F7 | Shell text broken by re-printing | rtk #3197 | Never re-serialise. Rewrite only one simple command, original string otherwise |
| F8 | Original not recoverable | headroom #2616, #3544 | No wall-clock TTL inside a session. Recovery through the plain CLI, which works without MCP |
| F9 | Reference to content the model no longer has | [derived]; dedup in sqz | Dedup keyed by session + agent id + compaction epoch; reset on compaction; off in subagents until proven |
| F10 | Permission bypass | rtk #260, #4282; context-mode #1433 | Never return `allow`. Unreadable settings -> do nothing. MCP must not offer a general exec or a file read that skips deny rules |
| F11 | Extra classifier cost in auto mode | rtk #4627 | Prefer PostToolUse on success; rewrite only commands with a proven net win; document it |
| F12 | Prompt cache broken | headroom #2438, caveman #1685 | Decide once at creation, deterministic bytes, never edit history, stable tool list, no timestamps in instructions |
| F13 | Fighting the host's compactor | rtk #3703 | Know the host thresholds of section 3. Result must beat what the host would have shown |
| F14 | Induced turns | rtk #3157, headroom #645, context-mode #1569 | Keep head metadata, paging ids and the actionable part. Track re-runs and recoveries as cost |
| F15 | Fixed overhead larger than the saving | context-mode evidence | Budget: <= 300 tokens always-on in total [derived]. MCP optional, few tools |
| F16 | Inflated meter | rtk #2805, context-mode #950 | Baseline = what the host would have delivered, not raw size. Same estimator on both sides. Negative values shown |
| F17 | Project's own tool replaced | rtk #1489 | Never change which program runs or its flags |
| F18 | Lossy edits inside code or diffs | headroom #5050 | Whole-line omission only; never delete tokens inside a line |
| F19 | Escape hatch not raw | rtk #3500 | `tw raw -- cmd` is byte-identical to running `cmd`; tested |
| F20 | Installer damage | sqz #21, caveman #808, #1361 | Idempotent, atomic write + backup, exact uninstall, never change unrelated host settings |
| F21 | Secrets kept on disk | sqz skips caching them | Store 0600 in a 0700 dir; do not persist output that matches secret patterns, and say so |
| F22 | Slow hook | headroom #5105, context-mode budget | Target p95 < 15 ms [derived], hard timeout, fail open to raw output |
| F23 | Tools suggested to an agent that lacks them | context-mode #1311 | Hints name only the `tw` CLI, only if it is on PATH |

## 5. Ranked opportunities

Ranking = expected net money effect x confidence x how poorly it is served today. All are our own designs [derived].

1. **Failure evidence keeper.** Claude Code gives a failing command ~10,000 characters and no file. Wrap known build/test commands (`tw run -- <cmd>`), stream to a store, print the first real error, each failing test with assertion and `file:line`, totals, and a recovery handle. This prevents re-runs, the most expensive turn type. RTK does part of it; its open #2317 shows the gap: correctness on odd failures. Unknown failure shape -> raw head + tail + handle.
2. **Net ledger with honest units.** Per event: what the host would have delivered, what we delivered, our overhead, later recoveries and identical re-runs, priced with cache write and read. Report `net` and `unknown`, never a bill percentage. No surveyed tool subtracts induced turns; sqz only reports them beside the total.
3. **`tw ab` paired evaluation.** Runs the same task on/off in alternating order, n >= 5, reads usage from the client's own result JSON, prints the interval and a verdict `less / more / same`. Must stay opt-in because it spends the user's money. Vendor numbers failed on method again and again.
4. **Structure-first shaping for 4-30k character results.** context-mode's replay saves only 0.2% in the 1-16 KB range, which held ~68% of bytes [derived from its table: (10.48+10.47)/30.84 MB]. Whole-line operations only: collapse repeated and progress lines, strip ANSI, group identical diagnostics, keep head metadata. Net-win gate.
5. **Exact dedup of unchanged results** (same command + same bytes, or a re-read of an unchanged file), safe across compaction (F9). Output like `unchanged since call 12 (sha ab12), 388 lines`. Fall back to full text if the epoch changed.
6. **Discovery cut: a small symbol map on demand.** `tw map <path|symbol>` with tree-sitter: definitions, references, ranges, with a token budget and residual-context figure. No daemon, embeddings or automatic injection. Best measured lever (CodeGraph -44% [vendor]) but a crowded field, so keep it small.
7. **Budgeted reads.** `tw read file` gives an outline with original line numbers when large, `-r A:B` exact lines. Explicit command only; never intercept a Read silently, since the file was opened to be edited.
8. **Overhead audit** (`tw doctor --context`): size of always-on instructions, MCP schemas, unused servers. Read-only advice. context-guru puts tool deferral at 2-5% [vendor]; Claude Code already defers MCP tools by default, so check `ENABLE_TOOL_SEARCH` first. https://code.claude.com/docs/en/env-vars.md
9. **Short output rules** in the plugin (<= 150 tokens). Low value on top of modern models (Caveman: 3% over "Answer concisely."). Ship off by default or skip.

**Not to build:** API proxy, ML token deletion, semantic cache, images of text, automatic model routing, memory. Each has a severe failure mode above or is another product.

## 6. Break-even arithmetic (use in the ledger) [derived]

Prices from context-mode's run, Opus 5.5 per million: input $4, output $20, cache read $0.20, cache write 5 min $5, 1 h $8 (try-it README). There cache read is 0.05x input; RTK's docs state 0.1x read and 1.25x write (https://github.com/rtk-ai/rtk/blob/develop/docs/guide/resources/troubleshooting.md). So **use a per-model price table, not one multiplier**, and verify it against provider docs.

```
saving(S, N)  = S * (write + N * read)          S tokens removed, N later calls in the same context
extra_turn(C) = C * read + out * output         C context size, out tokens written
```
Example: C = 60,000, out = 150 -> extra turn = $0.012 + $0.003 = $0.015. Removing S = 2,000 tokens saves $0.010 + N * $0.0004. **One induced turn cancels a 2,000-token saving until N reaches ~13 later calls.** This is why recovery rate matters more than compression ratio.

## 7. Interfaces this research implies (proposal, original)

Recovery marker (ASCII, one line, only when something was omitted):
```
[tw ab12cd34: 348 of 412 lines omitted; tw show ab12cd34 [-r A:B | -g PATTERN | --all]]
```
Stored record:
```json
{"id":"ab12cd34","v":1,"session":"...","agent":"main","epoch":0,"cwd":"...","cmd":"cargo test",
 "exit":101,"signal":null,"bytes":48211,"lines":412,"sha256":"...","secret":false,"created_ms":0}
```
Ledger event:
```json
{"id":"ab12cd34","host":"claude-code","host_would_deliver_chars":10000,"delivered_chars":2210,
 "raw_chars":48211,"overhead_chars":78,"estimator":"chars/4","kind":"run",
 "recovered_chars":0,"recovery_calls":0,"identical_rerun":false}
```
`net = host_would_deliver - delivered - overhead - recovered`, and `recovery_calls` are priced separately as turns.

Publishing rules for our README: state the baseline, n, model, client version, interval and losses; never show a bill percentage without a paired run; keep rows where TokWisp loses.

## 8. UNCONFIRMED

- JetBrains posts (RTK, Ponytail, Caveman) returned HTTP 403; figures come from quotes in GitHub issues, RTK's blog, Caveman's docs or a search summary. The search summary and Caveman's docs disagree on the task count (82 vs 86).
- tokbench replication results after the N=1 pilot: the write-up page returned no content. The n=3 figures here come from the author's comment in headroom #645.
- Whether RTK, context-mode or sqz expire dedup references on compaction.
- Aider repo map: no measured token saving found.
- Codex hook limits: taken from RTK's table, not checked against Codex source here.
- Which issues marked closed are fixed in the latest release: only the tracker state was checked; no product was run except the installed context-mode hook observed in 2.3.
- Whether a Bash hook sees the host-truncated or the full output in `PostToolUse`: check in the Claude Code notes.
