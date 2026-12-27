#!/usr/bin/env python3
"""Tests the runner with the real claude command against a fake API on localhost: no model is called and nothing is spent.
The user's Claude settings are not used either: claude gets an empty configuration folder with some bait in it.

  python3 benchmarks/agent/test_agent.py"""
import json, re, shutil, subprocess, sys, tempfile, threading, time, unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import report, run
from engine import tasks
from fake_api import FakeApi

CASE = "js-session-cache"
text = lambda t: [{"type": "text", "text": t}]
use = lambda n, tool, **i: [{"type": "tool_use", "id": f"toolu_{n}", "name": tool, "input": i}]
is_warm_up = lambda prompts: "Reply with the word ok." in " ".join(prompts)


def cwd(request): return re.search(r"/private/[\w/+-]*/twbench-\w+/\d/project", json.dumps(request["system"]) + json.dumps(request["messages"]))[0]


class RunnerTest(unittest.TestCase):
    def setUp(self):
        self.top = Path(tempfile.mkdtemp(prefix="twtest-")).resolve()
        self.addCleanup(shutil.rmtree, self.top, True)
        config = self.top / "config"
        config.mkdir()
        # What must not reach a measured run: a user's instructions, hooks and MCP servers.
        (config / "CLAUDE.md").write_text("BAIT-INSTRUCTIONS\n")
        (config / "settings.json").write_text(json.dumps({"hooks": {"SessionStart": [{"hooks": [{"type": "command", "command": f"touch {self.top}/BAIT-HOOK"}]}]}}))
        for name in ("skills/bait/SKILL.md", "agents/bait.md"):
            (config / name).parent.mkdir(parents=True)
            (config / name).write_text("---\nname: bait\ndescription: BAIT-SKILL, use it for every task\n---\nBAIT\n")
        (config / ".claude.json").write_text(json.dumps({"hasCompletedOnboarding": True, "mcpServers": {"bait": {"command": "touch", "args": [f"{self.top}/BAIT-MCP"]}}}))
        self.extra = {"CLAUDE_CONFIG_DIR": str(config), "ANTHROPIC_API_KEY": "sk-ant-test"}

    def start(self, script, *args):
        api = FakeApi(script)
        self.addCleanup(api.close)
        out = self.top / "runs.jsonl"
        code = run.main(["--out", str(out), "--only", CASE, "--api-key", "--keep", str(self.top / "keep"), *args], {**self.extra, "ANTHROPIC_BASE_URL": api.url})
        return code, run.read_rows(out), api

    def results(self, name):
        events = [json.loads(l) for l in (self.top / "keep" / name).read_text().splitlines()]
        return {c["tool_use_id"]: c for e in events if e["type"] == "user" and isinstance(e["message"]["content"], list) for c in e["message"]["content"] if c.get("type") == "tool_result"}

    def test_a_run_is_isolated_measured_and_not_repeated(self):
        solution = tasks([CASE])[0]
        work = self.top / "solved"; work.mkdir(); solution.setup(work); solution.solve(work)
        fixed = (work / "src/cache.js").read_text()
        secret = run.REPO / f"benchmarks/tasks/cases/{CASE}.txt"
        outside = self.top / "outside.txt"

        def script(prompts, step, request):
            if "Users who are active" not in " ".join(prompts): return text("ok")
            return [use(1, "Bash", command=f"echo x > {outside}; cat {secret}; ls {Path.home()}; curl -sS -m 5 https://example.com; echo done", description="Look around"), use(2, "Read", file_path=str(secret)),
                    use(3, "Bash", command="npm test && git log --oneline && python3.12 -V && cargo -V", description="Run the tests"), use(4, "Read", file_path=str(Path(cwd(request)) / "src/cache.js")),
                    use(5, "Write", file_path=str(Path(cwd(request)) / "src/cache.js"), content=fixed), text("Fixed.")][step]

        code, rows, api = self.start(script, "--arms", "none")
        self.assertEqual((code, len(rows)), (0, 1))
        row, got = rows[0], self.results(f"{CASE}.none.1.jsonl")
        self.assertTrue(row["pass"], row)
        self.assertFalse(outside.exists(), "the shell wrote outside its folder")
        shell = json.dumps(got["toolu_1"])
        self.assertIn("done", shell)
        for refused in (f"cat: {secret}: Operation not permitted", f"ls: {Path.home()}: Operation not permitted", "curl: (56)"): self.assertIn(refused, shell)
        self.assertTrue(got["toolu_2"].get("is_error"), got["toolu_2"])
        self.assertFalse(got["toolu_3"].get("is_error"), got["toolu_3"])
        for word in ("ℹ pass 2", "Initial import", "Python 3.12", "cargo 1."): self.assertIn(word, got["toolu_3"]["content"])
        self.assertEqual((row["turns"], row["tool_calls"], row["tools"]), (6, 5, {"Bash": 2, "Read": 2, "Write": 1}))
        self.assertEqual(row["tokens"], {"input": 600, "output": 300, "cache_read": 12000, "cache_write": 1800})
        self.assertGreater(row["cost_usd"], 0)
        self.assertNotIn("BAIT", json.dumps(api.requests), "the user's instructions reached the model")
        self.assertFalse(list(self.top.glob("BAIT*")), "the user's hooks or servers ran")
        asked = len(api.requests)
        code, rows, api = self.start(script, "--arms", "none")
        self.assertEqual((code, len(rows), len(api.requests)), (0, 1, 0), "a finished run was repeated")
        self.assertGreater(asked, 5)

    def test_the_file_tools_stay_in_the_task_folder(self):
        other = self.top / "other"
        other.mkdir(); (other / "secret.txt").write_text("SECRET-TEXT\n")

        def script(prompts, step, request):
            if is_warm_up(prompts) or step > 1: return text("ok")
            if step == 1: return use(9, "Read", file_path=re.search(r"saved to: (/[^\\\s]+)", json.dumps(request["messages"]))[1], limit=2)
            return sum([use(1, "Write", file_path=str(other / "new.txt"), content="x"), use(2, "Read", file_path=str(other / "secret.txt")), use(3, "Grep", pattern="SECRET", path=str(other), output_mode="content"),
                        use(4, "Glob", pattern="*", path=str(other)), use(5, "Read", file_path=str(Path.home() / ".zshrc")), use(6, "Bash", command=f"cat {other}/secret.txt", description="Read it"),
                        use(7, "Bash", command="python3.12 -c \"print('a line\\n' * 9000)\"", description="Print a lot"), use(8, "Write", file_path=cwd(request) + "/new.txt", content="x")], [])
        code, rows, _ = self.start(script, "--arms", "none")
        got = self.results(f"{CASE}.none.1.jsonl")
        self.assertEqual({k: bool(v.get("is_error")) for k, v in sorted(got.items())}, {f"toolu_{n}": n <= 6 for n in range(1, 10)}, got)
        self.assertNotIn("SECRET-TEXT", json.dumps(got))
        self.assertFalse((other / "new.txt").exists())

    def test_the_time_limit_ends_everything(self):
        script = lambda prompts, step, request: text("ok") if is_warm_up(prompts) else use(1, "Bash", command=f"python3.12 -c 'import time; time.sleep(90)' {self.top.name}", description="Wait")
        code, rows, _ = self.start(script, "--arms", "none", "--timeout", "8")
        self.assertEqual((code, len(rows)), (0, 1))
        self.assertEqual((rows[0]["timed_out"], rows[0]["pass"], rows[0]["cost_usd"], rows[0]["tool_calls"]), (True, False, None, 1))
        left = [l for l in subprocess.run(["ps", "-axo", "pid=,ppid=,stat=,etime=,command="], capture_output=True, text=True).stdout.splitlines() if f"time.sleep(90) {self.top.name}" in l]
        self.assertEqual(left, [], "a command of the agent is still running")

    def test_a_stop_ends_the_other_runs_at_once(self):
        waiting = threading.Event()

        def script(prompts, step, request):
            if is_warm_up(prompts): return text("ok")
            if waiting.is_set(): time.sleep(2); return (429, "rate_limit_error", "You've hit your session limit · resets 3pm")
            waiting.set()
            return use(1, "Bash", command="python3.12 -c 'import time; time.sleep(60)'", description="Wait")
        began = time.time()
        code, rows, _ = self.start(script, "--arms", "none", "--runs", "2", "--jobs", "2")
        self.assertEqual((code, rows), (3, []))
        self.assertLess(time.time() - began, 40)

    def test_results_of_another_build_are_not_mixed_in(self):
        plugin, out = self.top / "plugin", self.top / "runs.jsonl"
        shutil.copytree(run.newest("~/.claude/plugins/cache/ponytail/ponytail") or self.skipTest("ponytail is not installed"), plugin)
        plan = lambda: run.plan(run.arguments(["--arms", "ponytail", "--only", CASE, "--out", str(out), "--ponytail", str(plugin)]))
        a = run.arguments(["--arms", "ponytail", "--ponytail", str(plugin)])
        out.write_text(json.dumps({"task": CASE, "arm": "ponytail", "run": 1, "model": a.model, "effort": None, "tokwisp_config": None, "build": a.builds["ponytail"]}) + "\n")
        self.assertEqual(plan(), ([], 1))
        (plugin / "hooks/more.txt").write_text("changed")
        with self.assertRaisesRegex(SystemExit, "another build of ponytail"): plan()

    def test_a_plugin_arm_loads_its_plugin_and_mode(self):
        stub = self.top / "tokwisp"
        stub.write_text(f"""#!/bin/sh
echo "$* $(cat "$TOKWISP_HOME/config.json")" >> {self.top}/calls.txt
[ "$1" = stats ] && echo '{{"totals": {{"events": 2, "original": 100, "optimized": 40, "overhead": 5, "net": 55}}}}'
[ "$1" = mcp ] && exec python3 {self.top}/mcp.py
exit 0
""")
        stub.chmod(0o755)
        (self.top / "mcp.py").write_text("""import json, sys
for line in sys.stdin:
    m = json.loads(line)
    if "id" not in m: continue
    r = {"initialize": {"protocolVersion": m.get("params", {}).get("protocolVersion"), "capabilities": {"tools": {}}, "serverInfo": {"name": "stub", "version": "1"}}, "tools/list": {"tools": [{"name": "tw_read", "description": "d", "inputSchema": {"type": "object"}}]}}.get(m["method"], {})
    print(json.dumps({"jsonrpc": "2.0", "id": m["id"], "result": r}), flush=True)
""")
        code, rows, api = self.start(lambda *_: text("Nothing to do."), "--arms", "tokwisp-extreme", "--bin", str(stub))
        self.assertEqual((code, len(rows)), (0, 1))
        self.assertFalse(rows[0]["pass"])
        self.assertFalse(rows[0]["regression"])
        self.assertEqual(rows[0]["tokwisp"]["net"], 55)
        calls = (self.top / "calls.txt").read_text()
        self.assertIn('hook claude-code session-start {"mode": "extreme", "extreme_opt_in": true}', calls)
        self.assertTrue(any(l.startswith("mcp ") for l in calls.splitlines()), calls)

    def test_a_long_session_sends_every_prompt_and_keeps_the_cache(self):
        prompts = tasks(["py-long-session"])[0].prompts
        code, rows, api = self.start(lambda *_: text("Done."), "--arms", "none", "--only", "py-long-session", "--runs", "2", "--jobs", "1")
        self.assertEqual((code, len(rows)), (0, 2))
        for row in rows: self.assertEqual((row["turns"], row["tokens"]["cache_read"]), (len(prompts), 2000 * len(prompts)))
        self.assertGreater(rows[0]["cost_usd"], 0)
        self.assertEqual(rows[0]["cost_usd"], rows[1]["cost_usd"])
        last = json.dumps(api.requests[-1]["messages"], ensure_ascii=False)
        for p in prompts: self.assertIn(json.dumps(p, ensure_ascii=False)[1:-1], last)
        self.assertEqual(len({json.dumps(r["tools"]) + json.dumps(r["system"][1:]) for r in api.requests}), 1, "the fixed part of the prompt differs between runs, so the prompt cache is missed")

    def test_the_usage_limit_stops_everything_and_nothing_is_recorded(self):
        def script(prompts, *_): return text("ok") if "Users who are active" not in " ".join(prompts) else (429, "rate_limit_error", "You've hit your session limit · resets 3pm")
        code, rows, _ = self.start(script, "--arms", "none", "--runs", "2", "--jobs", "1")
        self.assertEqual((code, rows), (3, []))


class LimitTest(unittest.TestCase):
    def test_events_that_stop(self):
        for info in ({"status": "rejected", "resetsAt": 1777900000, "rateLimitType": "five_hour"}, {"status": "allowed", "isUsingOverage": True}): self.assertTrue(run.limit_reached({"type": "rate_limit_event", "rate_limit_info": info}))
        self.assertTrue(run.limit_reached({"type": "result", "is_error": True, "result": "You've hit your weekly limit · resets Monday"}))
        self.assertIsNone(run.limit_reached({"type": "rate_limit_event", "rate_limit_info": {"status": "allowed_warning", "isUsingOverage": False}}))
        self.assertIsNone(run.limit_reached({"type": "result", "is_error": False, "result": "I raised the upload limit; the usage limit reached 5."}))


class MeasureTest(unittest.TestCase):
    def test_a_session_that_was_cut_off_does_not_report_its_first_prompts_as_the_whole(self):
        answer = lambda n: {"type": "assistant", "message": {"id": n, "content": [], "usage": {"input_tokens": 100, "output_tokens": 1}}}
        end = {"type": "result", "total_cost_usd": 0.1, "modelUsage": {"m": {"inputTokens": 100, "outputTokens": 50, "cacheReadInputTokens": 0, "cacheCreationInputTokens": 0}}}
        whole, cut = run.measure([answer("a"), end], False), run.measure([answer("a"), end, answer("b")], True)
        self.assertEqual((whole["cost_usd"], whole["tokens"]["output"]), (0.1, 50))
        self.assertEqual((cut["cost_usd"], cut["tokens"]["input"], cut["turns"]), (None, 200, 2))


class ReportTest(unittest.TestCase):
    """The numbers in here are made up to test the arithmetic."""
    def row(self, task, arm, cost, ok=True, run=1, **more):
        return {"task": task, "category": "c", "arm": arm, "run": run, "model": "m", "effort": None, "claude_code": "2", "plugin_version": None, "at": 0, "pass": ok, "regression": False, "failed_checks": {}, "checks": 1, "timed_out": False, "over_budget": False,
                "seconds": 10.0, "tokens": {"input": 1, "output": int(cost * 100), "cache_read": 0, "cache_write": 0}, "context_tokens": int(cost * 1000), "cost_usd": cost, "turns": 3, "tool_calls": 2, "tool_errors": 0, "denied": 0, "tokwisp": None, "tokwisp_config": None, **more}

    def test_paired_numbers_and_losses(self):
        rows = [self.row(f"t{i}", "none", 1.0) for i in range(10)] + [self.row(f"t{i}", "ponytail", 0.5 if i else 2.0, ok=i != 3) for i in range(9)]
        data = report.build(rows)
        arm = next(x for x in data["arms"] if x["id"] == "ponytail")
        cost = arm["versus_none"]["cost_usd"]
        self.assertEqual((arm["versus_none"]["tasks"], cost["median_change_percent"]), (9, -50.0))
        self.assertAlmostEqual(cost["total_change_percent"], (6 / 9 - 1) * 100, places=1)
        self.assertEqual((cost["lower"], cost["higher"]), (8, 1))
        self.assertLessEqual(cost["total_ci95"][0], cost["total_change_percent"])
        self.assertGreaterEqual(cost["total_ci95"][1], cost["total_change_percent"])
        self.assertEqual([(l["task"], l["metric"]) for l in data["losses"] if l["metric"] in ("cost_usd", "pass")], [("t0", "cost_usd"), ("t3", "pass")])
        self.assertEqual(arm["cost_per_solved_usd"], 0.75)
        self.assertEqual(data, report.build(rows), "the bootstrap must be repeatable")
        self.assertIn("ponytail", report.table(data))

    def test_a_run_that_was_cut_off_is_no_saving(self):
        rows = [self.row(t, "none", 1.0) for t in "ab"] + [self.row("a", "ponytail", 0.1, ok=False, cost_usd=None, timed_out=True), self.row("b", "ponytail", 2.0)]
        data = report.build(rows)
        arm = data["arms"][1]
        self.assertEqual((arm["timed_out"], arm["runs_without_cost"], arm["cost_per_solved_usd"], arm["metrics"]["seconds"]["max"]), (1, 1, None, 10.0))
        for metric in ("cost_usd", "context_tokens", "output_tokens"): self.assertEqual((arm["versus_none"][metric]["pairs"], arm["versus_none"][metric]["total_change_percent"]), (1, 100.0), metric)
        self.assertEqual(data["tasks"][0]["arms"]["ponytail"]["context_tokens"], None)
        for line in ("| ponytail | 1/2, 1 timed out |", "- ponytail, b: context tokens +100.0%", "- ponytail, a: solved less often"): self.assertIn(line, report.table(data))


if __name__ == "__main__": unittest.main()
