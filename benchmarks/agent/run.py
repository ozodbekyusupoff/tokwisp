#!/usr/bin/env python3
"""Lets Claude Code solve the benchmark tasks with and without a token saver, and grades every result with hidden tests.

THIS SPENDS MODEL USAGE of the account that the claude command is logged in to. See benchmarks/README.md.

  python3 benchmarks/agent/run.py --dry-run
  python3 benchmarks/agent/run.py [--arms none,ponytail,tokwisp-auto] [--only task,task] [--runs N] [--jobs N]

Finished runs are kept in a JSONL file and skipped the next time, so the same command continues after a stop."""
import argparse, hashlib, json, os, queue, random, re, shutil, signal, subprocess, sys, tempfile, threading, time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
sys.path.insert(0, str(REPO / "benchmarks/tasks"))
from engine import TOOLCHAIN, copy_tree, tasks, tool_env

MODES = ["safe", "balanced", "aggressive", "extreme", "auto"]
ARMS = ["none", "ponytail", *(f"tokwisp-{m}" for m in MODES)]
TOOLS = ["Bash", "Read", "Edit", "Write", "Glob", "Grep", "Agent", "Skill"]  # nothing that reaches the network, other sessions or the user's devices
LIMIT = re.compile(r"hit your .{0,40}limit|usage limit reached|(session|weekly|5-hour|monthly spend) limit", re.I)


class Stop(Exception): """Nothing more can be measured now. The run in hand is not recorded."""
class Invalid(Exception): """This one run says nothing about the arm (an API error, for example). It is not recorded and can be repeated."""


def newest(folder):
    found = sorted((p for p in Path(folder).expanduser().glob("*") if (p / ".claude-plugin/plugin.json").exists()), key=lambda p: [int(n) for n in re.findall(r"\d+", p.name)])
    return found[-1] if found else None


def plugin_of(arm, a): return None if arm == "none" else a.ponytail if arm == "ponytail" else a.plugin


def version_of(plugin): return json.loads((plugin / ".claude-plugin/plugin.json").read_text()).get("version") if plugin else None


def build_of(arm, a):
    """Changes when the plugin or the program does. Results of two builds must not end up in one table."""
    if arm == "none": return None
    plugin, found = plugin_of(arm, a), hashlib.sha256()
    files = [f for f in sorted(plugin.rglob("*")) if f.is_file() and f.name != "README.md"] + [a.bin] * arm.startswith("tokwisp-")
    for f in files: found.update(f"{f.name} {f.stat().st_size}\n".encode() + f.read_bytes())
    return found.hexdigest()[:12]


def settings(top):
    """The shell can write in the task folder and its caches only, has no network, and cannot read this benchmark, the rest of the home folder or the temporary folder, where other runs are graded.
    Claude reads these paths in the description of its shell, so they are the same in every arm."""
    read = [str(top), *(str(Path(p).expanduser().resolve()) for p in ("~/.cargo", "~/.rustup", Path(shutil.which("node")).resolve().parents[1]))]
    return json.dumps({
        "permissions": {"deny": [f"Read(/{REPO}/benchmarks/**)"]},
        "sandbox": {"enabled": True, "failIfUnavailable": True, "autoAllowBashIfSandboxed": True, "allowUnsandboxedCommands": False,
                    "filesystem": {"allowWrite": [str(top / "home")], "denyRead": [str(Path.home()), str(REPO / "benchmarks"), str(Path(tempfile.gettempdir()).resolve())], "allowRead": read},
                    "network": {"allowedDomains": []}}})


def command(arm, top, a):
    plugin = plugin_of(arm, a) and top / "plugin"
    # Read, Edit and the other file tools get no rule for all paths: without one they work in the task folder and are refused elsewhere.
    allowed, servers = ["Bash", "Agent", "Skill", f"Read(/{top}/**)"], {}
    if plugin and (plugin / ".mcp.json").exists():
        # --strict-mcp-config also drops the servers of a plugin, so they are named here the way the plugin would name them.
        text = (plugin / ".mcp.json").read_text().replace("${CLAUDE_PLUGIN_ROOT}", str(plugin))
        name = json.loads((plugin / ".claude-plugin/plugin.json").read_text())["name"]
        servers = {f"plugin_{name}_{k}": v for k, v in json.loads(text)["mcpServers"].items()}
        allowed += [f"mcp__{k}" for k in servers]
    return ["claude", "-p", "--input-format", "stream-json", "--output-format", "stream-json", "--verbose", "--model", a.model, *(["--effort", a.effort] if a.effort else []),
            "--setting-sources", "project,local", "--settings", settings(top), "--strict-mcp-config", "--mcp-config", json.dumps({"mcpServers": servers}),
            "--permission-mode", "acceptEdits", "--permission-prompts", "none", "--tools", ",".join(TOOLS), "--allowedTools", ",".join(allowed),
            "--no-session-persistence", "--max-budget-usd", str(a.max_usd), *(["--plugin-dir", str(plugin)] if plugin else [])]


def environment(arm, top, a, extra):
    """No variable of the surrounding session gets in: not its settings, and not an API key that would be billed instead of the login."""
    env = {k: v for k, v in os.environ.items() if (k == "CLAUDE_CONFIG_DIR" or not k.startswith(("CLAUDE", "TOKWISP", "PONYTAIL", "MCP_"))) and (a.api_key or not k.startswith("ANTHROPIC"))}
    env |= tool_env(top / "home") | {"CLAUDE_CODE_DISABLE_CLAUDE_MDS": "1", "CLAUDE_CODE_DISABLE_AUTO_MEMORY": "1", "CLAUDE_CODE_SYNC_PLUGINS": "0", "CLAUDE_CODE_SYNC_SKILLS": "0", "DISABLE_AUTOUPDATER": "1", "PONYTAIL_DEFAULT_MODE": "full"}
    if arm.startswith("tokwisp-"):
        mode, home = arm.removeprefix("tokwisp-"), top / "home/tokwisp"
        home.mkdir(parents=True, exist_ok=True)
        # Only what was asked for: every other setting, wrap = "never" among them, stays at the default TokWisp ships with.
        (home / "config.json").write_text(json.dumps({**a.tokwisp_config, "mode": mode, "extreme_opt_in": mode == "extreme"}))
        env |= {"TOKWISP_HOME": str(home), "TOKWISP_BIN": str(top / "bin/tokwisp")}
    return env | extra


def check_start(init, arm, a):
    """The first event of the stream lists what was loaded. A run with anything else in it would measure the wrong thing."""
    plugin = plugin_of(arm, a)
    want = {json.loads((plugin / ".claude-plugin/plugin.json").read_text())["name"]} if plugin else set()
    have = {p["name"] for p in init.get("plugins", []) if p.get("path") != "builtin"}
    if have != want: raise Stop(f"{arm}: loaded plugins are {sorted(have)}, expected {sorted(want)}. {init.get('plugin_errors') or ''}")
    foreign = [s["name"] for s in init.get("mcp_servers", []) if not any(s["name"].startswith(f"plugin_{w}_") for w in want)]
    if foreign: raise Stop(f"{arm}: other MCP servers are loaded: {foreign}")
    failed = [s["name"] for s in init.get("mcp_servers", []) if s.get("status") == "failed"]
    if failed: raise Stop(f"{arm}: the MCP server does not start: {failed}")
    if init.get("apiKeySource", "none") != "none" and not a.api_key: raise Stop("claude uses an API key, which is billed per token. Log in with a subscription, or pass --api-key if that is what you want.")


def limit_reached(event):
    """The reason to stop, or None. Extra usage that costs money on top of a subscription counts as the limit too."""
    if event["type"] == "rate_limit_event":
        info = event.get("rate_limit_info", {})
        if info.get("status") == "rejected" or info.get("isUsingOverage"):
            at = f", it resets at {time.strftime('%Y-%m-%d %H:%M', time.localtime(info['resetsAt']))}" if info.get("resetsAt") else ""
            return f"usage limit reached ({info.get('rateLimitType', 'unknown')}){at}"
    if event["type"] == "result" and event.get("is_error") and (event.get("api_error_status") == 429 or LIMIT.search(str(event.get("result")))): return str(event.get("result"))
    return None


def end_tree(p):
    """Claude starts shell commands in sessions of their own, so ending its process group alone would leave them running."""
    if p.poll() is None:
        rows = [tuple(map(int, l.split())) for l in subprocess.run(["ps", "-axo", "pid=,ppid="], capture_output=True, text=True).stdout.splitlines()]
        tree = [p.pid]
        for pid in tree: tree += [child for child, parent in rows if parent == pid]
        for pid in tree:
            try: os.kill(pid, signal.SIGKILL)
            except ProcessLookupError: pass
    try: os.killpg(p.pid, signal.SIGKILL)
    except (ProcessLookupError, PermissionError): pass


def talk(prompts, cmd, work, env, timeout, first, stop):
    """Sends the prompts one after the other and returns all events and whether time ran out. Ends early when `stop` is set."""
    p = subprocess.Popen(cmd, cwd=work, env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, start_new_session=True)
    end, late, errors, left, events = time.monotonic() + timeout, threading.Event(), [], list(prompts), []
    def watch():
        while p.poll() is None:
            if time.monotonic() > end: late.set()
            if late.is_set() or stop.is_set(): return end_tree(p)
            time.sleep(0.2)
    reader = threading.Thread(target=lambda: errors.append(p.stderr.read()), daemon=True)
    threading.Thread(target=watch, daemon=True).start(); reader.start()
    def ask():
        try: p.stdin.write(json.dumps({"type": "user", "message": {"role": "user", "content": left.pop(0)}}) + "\n"); p.stdin.flush()
        except BrokenPipeError: pass
    try:
        ask()
        for line in p.stdout:
            try: event = json.loads(line)
            except ValueError: continue  # the last line can be cut off when the run is ended
            events.append(event)
            if event["type"] == "system" and event.get("subtype") == "init": first(event)
            if why := limit_reached(event): raise Stop(why)
            if event["type"] == "result":
                if left and not event.get("is_error"): ask()
                else: p.stdin.close()
        p.wait(); reader.join(5)
    finally:
        end_tree(p); p.wait(); reader.join(5)
        for pipe in (p.stdin, p.stdout, p.stderr):
            try: pipe.close()
            except BrokenPipeError: pass
    if stop.is_set(): raise Stop("ended together with the others")
    return events, late.is_set(), "".join(errors)


def measure(events, late):
    """Tokens and cost as the CLI reports them; its numbers include subagents. A run that was cut off has no final report, only those of
    earlier prompts: its tokens are added up from the messages, are a lower bound, and it has no cost."""
    ends = [] if late else [e for e in events if e["type"] == "result"]
    messages = {e["message"]["id"]: e["message"] for e in events if e["type"] == "assistant"}
    calls = {c["id"]: c["name"] for e in events if e["type"] == "assistant" for c in e["message"]["content"] if c["type"] == "tool_use"}
    results = {c["tool_use_id"]: c for e in events if e["type"] == "user" and isinstance(e["message"]["content"], list) for c in e["message"]["content"] if c.get("type") == "tool_result"}
    if ends and ends[-1].get("modelUsage"):
        used = ends[-1]["modelUsage"].values()
        tokens = {name: sum(u.get(key, 0) for u in used) for name, key in (("input", "inputTokens"), ("output", "outputTokens"), ("cache_read", "cacheReadInputTokens"), ("cache_write", "cacheCreationInputTokens"))}
    else:
        tokens = {name: sum(m.get("usage", {}).get(key) or 0 for m in messages.values()) for name, key in (("input", "input_tokens"), ("output", "output_tokens"), ("cache_read", "cache_read_input_tokens"), ("cache_write", "cache_creation_input_tokens"))}
    by_tool = {n: list(calls.values()).count(n) for n in sorted(set(calls.values()))}
    return {"tokens": tokens, "context_tokens": tokens["input"] + tokens["cache_read"] + tokens["cache_write"], "cost_usd": round(ends[-1]["total_cost_usd"], 6) if ends else None, "models": sorted(ends[-1].get("modelUsage", {})) if ends else [],
            "turns": len(messages), "tool_calls": len(calls), "tools": by_tool, "tool_errors": sum(bool(r.get("is_error")) for r in results.values()),
            "tool_result_chars": sum(len(c if isinstance(c, str) else json.dumps(c, ensure_ascii=False)) for c in (r.get("content", "") for r in results.values())), "denied": sum(len(e.get("permission_denials") or []) for e in ends)}


def own_numbers(env):
    """What TokWisp itself says it saved in this run."""
    try: t = json.loads(subprocess.run([env["TOKWISP_BIN"], "stats", "--all", "--json"], env=env, capture_output=True, text=True, timeout=20, check=True).stdout)["totals"]
    except (OSError, subprocess.SubprocessError, ValueError, KeyError) as e: return {"error": repr(e)[:200]}
    return {k: t.get(k) for k in ("events", "original", "optimized", "overhead", "net", "expansions", "latency_ms_median")}


def one(task, arm, run, a, top, extra={}):
    """`top` is new for this run, but its path is used again by later ones: a new path would change the prompt and so miss the prompt cache every time."""
    try:
        work = top / "project"
        for folder in (work, top / "home", top / "bin"): folder.mkdir(parents=True)
        if plugin_of(arm, a): copy_tree(plugin_of(arm, a), top / "plugin")
        if arm.startswith("tokwisp-"):
            shutil.copy2(a.bin, top / "bin/tokwisp")
            (top / "bin/tw").symlink_to("tokwisp")  # the same program under its short name, as it is installed
        if task: task.setup(work)
        env, seen = environment(arm, top, a, extra), {}
        def first(init):
            if not seen: check_start(init, arm, a)
            seen.update(init)
        began = time.time()
        events, late, errors = talk(task.prompts if task else ["Reply with the word ok."], command(arm, top, a), work, env, a.timeout * (len(task.prompts) if task else 1), first, a.stop)
        seconds = round(time.time() - began, 1)
        ends = [e for e in events if e["type"] == "result"]
        if not seen: raise Stop(f"claude did not start: {(errors or json.dumps(events))[-400:].strip()}")
        if not late:
            if not ends: raise Invalid(f"no result: {errors[-300:].strip()}")
            if ends[-1].get("is_error") and ends[-1].get("subtype") != "error_max_budget_usd": raise Invalid(str(ends[-1].get("result") or ends[-1].get("subtype"))[:300])
        if not task: return None
        if a.keep: a.keep.mkdir(parents=True, exist_ok=True); (a.keep / f"{task.id}.{arm}.{run}.jsonl").write_text("".join(json.dumps(e) + "\n" for e in events))
        grade = task.grade(work)
        return {"task": task.id, "category": task.category, "arm": arm, "run": run, "model": a.model, "effort": a.effort, "claude_code": seen.get("claude_code_version"), "plugin_version": version_of(plugin_of(arm, a)), "build": a.builds[arm], "at": int(began),
                "pass": grade["pass"], "regression": grade["regression"], "failed_checks": {k: v.replace(str(Path.home()), "~") for k, v in grade["checks"].items() if v}, "checks": len(grade["checks"]), "timed_out": late,
                "over_budget": not late and ends[-1].get("subtype") == "error_max_budget_usd", "seconds": seconds, **measure(events, late), "tokwisp": own_numbers(env) if arm.startswith("tokwisp-") else None, "tokwisp_config": a.tokwisp_config if arm.startswith("tokwisp-") else None}
    finally: shutil.rmtree(top, ignore_errors=True)


def read_rows(path): return [json.loads(l) for l in path.read_text().splitlines() if l.strip()] if path.exists() else []


def plan(a):
    same = [r for r in read_rows(a.out) if r["model"] == a.model and r["effort"] == a.effort and r["tokwisp_config"] in (None, a.tokwisp_config)]
    if old := sorted({r["arm"] for r in same if r["arm"] in a.builds and r["build"] != a.builds[r["arm"]]}): raise SystemExit(f"{a.out} has runs of another build of {', '.join(old)}. Use a new --out file, or move that one away.")
    done = {(r["task"], r["arm"], r["run"]) for r in same}
    todo, order = [], random.Random(7)
    for run in range(1, a.runs + 1):
        chosen = tasks(a.only and a.only.split(","))
        order.shuffle(chosen)
        for task in chosen:  # all arms of one task run close together, in a changing order
            arms = list(a.arms)
            order.shuffle(arms)
            todo += [(task, arm, run) for arm in arms]
    return [j for j in todo if (j[0].id, j[1], j[2]) not in done], len(todo)


def arguments(argv=None):
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--arms", default=",".join(ARMS), help="default: all"); p.add_argument("--only", help="task ids, separated by commas"); p.add_argument("--runs", type=int, default=1, help="repetitions of every task in every arm")
    p.add_argument("--model", default="claude-sonnet-5-6", help="full model id, the same for all arms"); p.add_argument("--effort", help="passed to claude --effort for all arms"); p.add_argument("--jobs", type=int, default=3, help="runs at the same time")
    p.add_argument("--timeout", type=int, default=900, help="seconds per prompt"); p.add_argument("--max-usd", type=float, default=3.0, help="limit of one run, in the CLI's own estimate")
    p.add_argument("--out", type=Path, default=HERE / "work/runs.jsonl"); p.add_argument("--keep", type=Path, help="folder for the complete event streams")
    p.add_argument("--ponytail", type=Path, default=newest("~/.claude/plugins/cache/ponytail/ponytail"), help="folder of the ponytail plugin"); p.add_argument("--plugin", type=Path, default=REPO / "integrations/claude-code", help="folder of the TokWisp plugin")
    p.add_argument("--bin", type=Path, default=REPO / "target/release/tokwisp", help="TokWisp program"); p.add_argument("--tokwisp-config", type=json.loads, default={}, metavar="JSON", help="TokWisp settings besides the mode"); p.add_argument("--api-key", action="store_true", help="allow ANTHROPIC_* variables: usage is billed to that key"); p.add_argument("--dry-run", action="store_true", help="say what would run and stop")
    a = p.parse_args(argv)
    a.arms = a.arms.split(",")
    if bad := set(a.arms) - set(ARMS): p.error(f"unknown arm: {', '.join(sorted(bad))}")
    if "ponytail" in a.arms and not a.ponytail: p.error("ponytail is not installed; give --ponytail FOLDER or leave the arm out")
    if any(x.startswith("tokwisp") for x in a.arms):
        if not os.access(a.bin, os.X_OK): p.error(f"{a.bin} is missing; run: cargo build --release")
        if not (a.plugin / ".claude-plugin/plugin.json").exists(): p.error(f"no plugin in {a.plugin}")
    else: a.bin = None
    for name in ("plugin", "ponytail", "bin", "keep"):
        if getattr(a, name): setattr(a, name, getattr(a, name).resolve())
    if not TOOLCHAIN.exists(): p.error("run once: npm ci --prefix benchmarks/tasks/toolchain")
    a.builds, a.stop = {arm: build_of(arm, a) for arm in a.arms}, threading.Event()
    return a


def main(argv=None, extra={}):
    a = arguments(argv)
    todo, total = plan(a)
    print(f"{len(todo)} of {total} runs to do: {len(a.arms)} arms, model {a.model}, results in {a.out}")
    if a.dry_run or not todo: return 0
    a.out.parent.mkdir(parents=True, exist_ok=True)
    stop, reason, lock, errors, done = a.stop, [], threading.Lock(), [0], [0]
    jobs, arms = min(a.jobs, len(todo)), [x for x in a.arms if x in {arm for _, arm, _ in todo}]

    root, free = Path(tempfile.mkdtemp(prefix="twbench-")).resolve(), queue.Queue()
    for n in range(jobs): free.put(root / str(n + 1))

    def job(item, top=None):
        if stop.is_set(): return
        task, arm, run = item
        mine = top or free.get()
        try: row = one(task, arm, run, a, mine, extra)
        except Stop as e: reason.append(str(e)); stop.set(); return
        except Invalid as e:
            with lock:
                errors[0] += 1
                print(f"{task.id if task else 'warm-up':24} {arm:19} not recorded: {e}", flush=True)
                if errors[0] >= 5: reason.append(f"5 runs without a result, the last one: {e}"); stop.set()
            return
        except Exception: stop.set(); raise
        finally:
            if not top: free.put(mine)
        if not row: return
        with lock, open(a.out, "a") as f:
            errors[0] = 0; done[0] += 1
            f.write(json.dumps(row, ensure_ascii=False) + "\n")
            print(f"{row['task']:24} {arm:19} {'pass' if row['pass'] else 'FAIL'}{' REGRESSION' if row['regression'] else ''}  turns {row['turns']:3}  context {row['context_tokens']:9,}  out {row['tokens']['output']:6,}  "
                  f"${row['cost_usd'] or 0:.3f}  {row['seconds']:.0f}s  {'timed out ' if row['timed_out'] else ''}{'; '.join(row['failed_checks'])[:80]}", flush=True)
    def warm_up(top):
        """One tiny run per arm and folder fills the prompt cache, so that no measured run pays for that alone."""
        for arm in arms: job((None, arm, 0), top)
    try:
        for work, items in ((warm_up, list(free.queue)), (job, todo)):
            with ThreadPoolExecutor(jobs) as pool:
                try: list(pool.map(work, items))
                except KeyboardInterrupt: reason.append("interrupted"); stop.set()
    finally: shutil.rmtree(root, ignore_errors=True)
    if reason: print(f"\nStopped: {reason[0]}\n{done[0]} runs were added, {len(todo) - done[0]} are left. Run the same command again to continue.")
    else: print(f"\n{done[0]} runs were added. Next: python3 benchmarks/agent/report.py")
    return 3 if stop.is_set() else 0


if __name__ == "__main__": sys.exit(main())
