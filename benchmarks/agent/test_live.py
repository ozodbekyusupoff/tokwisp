#!/usr/bin/env python3
"""Tests what the installed Claude Code really sends to the model when TokWisp's hooks are set up. The model is a fake API on localhost:
nothing is spent. Claude and TokWisp get empty configuration folders, so the user's settings are neither used nor changed.

  cargo build --release && python3 benchmarks/agent/test_live.py        TOKWISP_BIN=... tests another program"""
import json, os, re, shutil, subprocess, sys, tempfile, unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
from fake_api import FakeApi

BIN = Path(os.environ.get("TOKWISP_BIN") or HERE.parents[1] / "target/release/tokwisp")
LONG = "PASS src/unit/case_7.test.ts"  # one of 300 lines that only the original has
FAILURE = "FAIL src/pay.test.ts:41 expected 200, received 500"
TESTS = """for (let i = 0; i < 300; i++) console.log(`PASS src/unit/case_${i}.test.ts (5 ms)`);
if (process.argv[2]) console.log("%s");
process.exit(process.argv[2] ? 1 : 0);
""" % FAILURE
bash = lambda command: ("Bash", {"command": command, "description": "Run it"})


@unittest.skipUnless(shutil.which("claude"), "Claude Code is not installed: the claude command is missing")
@unittest.skipUnless(shutil.which("node"), "node is missing")
@unittest.skipUnless(os.access(BIN, os.X_OK), f"{BIN} is missing; run: cargo build --release")
class LiveTest(unittest.TestCase):
    def setUp(self):
        self.top = Path(tempfile.mkdtemp(prefix="twlive-")).resolve()
        self.addCleanup(shutil.rmtree, self.top, True)
        self.work, self.bin = self.top / "project", self.top / "bin"
        for folder in (self.work, self.bin, self.top / "home", self.top / "claude"): folder.mkdir()
        shutil.copy2(BIN, self.bin / "tokwisp")
        (self.bin / "tw").symlink_to("tokwisp")
        (self.work / "tests.js").write_text(TESTS)
        (self.work / "package.json").write_text(json.dumps({"scripts": {"test": "node tests.js", "test:bad": "node tests.js bad"}}))
        (self.work / "big.js").write_text("".join(f"export const v{i} = compute({i}); // line {i}\n" for i in range(300)))
        (self.top / "claude/.claude.json").write_text(json.dumps({"hasCompletedOnboarding": True}))
        self.env = {k: v for k, v in os.environ.items() if not k.startswith(("CLAUDE", "TOKWISP", "ANTHROPIC", "MCP_"))}
        self.env |= {"HOME": str(self.top / "home"), "CLAUDE_CONFIG_DIR": str(self.top / "claude"), "CODEX_HOME": str(self.top / "home/.codex"), "TOKWISP_HOME": str(self.top / "tokwisp"),
                     "PATH": f"{self.bin}:{os.environ['PATH']}", "DISABLE_AUTOUPDATER": "1", "ANTHROPIC_API_KEY": "sk-ant-test"}
        self.tw("init", "--agent", "claude", "--yes")

    def tw(self, *args): return subprocess.run([self.bin / "tokwisp", *args], env=self.env, cwd=self.work, capture_output=True, text=True, check=True).stdout

    def claude(self, *steps, mode="bypassPermissions", allow=(), deny=()):
        """Lets the "model" make these calls, one per answer. A step may be a function of the results so far. Returns the results as (text, is_error) and the last request."""
        def results(request):
            found = [c for m in request["messages"] if m["role"] == "user" and isinstance(m["content"], list) for c in m["content"] if c["type"] == "tool_result"]
            return [(c["content"] if isinstance(c["content"], str) else "".join(p.get("text", "") for p in c["content"]), bool(c.get("is_error"))) for c in found]
        def script(_, step, request):
            if step >= len(steps): return [{"type": "text", "text": "done"}]
            name, given = steps[step](results(request)) if callable(steps[step]) else steps[step]
            return [{"type": "tool_use", "id": f"toolu_{step}", "name": name, "input": given}]
        api = FakeApi(script)
        self.addCleanup(api.close)
        rules = [*(["--allowedTools", *allow] if allow else []), *(["--disallowedTools", *deny] if deny else [])]
        run = subprocess.run(["claude", "-p", "Do it", "--model", "claude-sonnet-5-6", "--permission-mode", mode, "--max-turns", "12", *rules], cwd=self.work, env=self.env | {"ANTHROPIC_BASE_URL": api.url},
                             stdin=subprocess.DEVNULL, capture_output=True, text=True, timeout=120)
        self.assertEqual(run.returncode, 0, run.stderr or run.stdout)
        got = results(api.requests[-1])
        self.assertEqual(len(got), len(steps), got)
        return got, json.dumps(api.requests[-1], ensure_ascii=False)

    def shortened(self, result, is_error=False):
        self.assertEqual(result[1], is_error, result)
        self.assertNotIn(LONG, result[0])
        self.assertRegex(result[0], r"\[TokWisp: .*expand tw_[0-9a-z]{10}\]$")

    def test_the_model_gets_the_short_text_and_can_expand_it(self):
        full = lambda got: bash(re.search(r"full text: (.+)\]$", got[0][0])[1])
        got, request = self.claude(bash("npm test"), full, mode="default", allow=("Bash(npm test)", "Bash(tw expand *)"))
        self.shortened(got[0])
        self.assertIn("full text: tw expand tw_", got[0][0], "tw on PATH is this program, so the note uses the short name")
        self.assertFalse(got[1][1], got[1])
        self.assertEqual(got[1][0].count("PASS src/unit/case_"), 300)
        self.assertIn("TokWisp shortens long tool output", request)

    def test_the_note_names_a_command_that_works_when_tw_is_not_on_path(self):
        self.env["PATH"] = self.env["PATH"].removeprefix(f"{self.bin}:")
        got, _ = self.claude(bash("npm test"), lambda got: bash(re.search(r"full text: (.+)\]$", got[0][0])[1]))
        self.shortened(got[0])
        self.assertIn(f"{self.bin}/tokwisp", got[0][0])
        self.assertFalse(got[1][1], got[1])
        self.assertIn(LONG, got[1][0])

    def test_a_repeated_read_becomes_a_note_with_a_working_command(self):
        read = ("Read", {"file_path": str(self.work / "big.js")})
        # Claude Code answers a plain second read itself; a new modification time makes it read the file again.
        got, _ = self.claude(read, bash("touch big.js"), read, read, lambda got: bash(re.search(r"\S*tw expand tw_\w{10}", got[2][0])[0]))
        self.assertIn("compute(299)", got[0][0])
        self.assertNotIn("compute(299)", got[2][0])
        self.assertIn("did not change since you read it earlier", got[2][0])
        self.assertNotIn("again shows", got[2][0])
        self.assertNotIn("compute(299)", got[3][0], "Claude Code answers this one itself, so the note must not promise the text here")
        self.assertFalse(got[4][1], got[4])
        self.assertIn("compute(299)", got[4][0])

    def test_by_default_no_command_is_rewritten_and_failed_output_stays_whole(self):
        self.assertEqual(self.tw("config", "get", "wrap").strip(), "never")
        got, _ = self.claude(bash("npm run test:bad"))
        self.assertTrue(got[0][1])
        self.assertIn(LONG, got[0][0])
        self.assertIn(FAILURE, got[0][0])
        self.assertNotIn("[TokWisp:", got[0][0])

    def test_wrap_auto_shortens_failures_only_where_nothing_is_asked(self):
        self.tw("config", "set", "wrap", "auto")
        got, _ = self.claude(bash("npm run test:bad"))
        self.shortened(got[0], is_error=True)
        self.assertIn("Exit code 1", got[0][0])
        self.assertIn(FAILURE, got[0][0])
        got, _ = self.claude(bash("npm run test:bad"), mode="default", allow=("Bash(npm run test:bad)",))
        self.assertIn(LONG, got[0][0])

    def test_wrap_always_needs_a_rule_of_its_own(self):
        self.tw("config", "set", "wrap", "always")
        got, _ = self.claude(bash("npm test"), mode="default", allow=("Bash(npm test)",))
        self.assertEqual(got[0], ("This command requires approval", True))
        got, _ = self.claude(bash("npm run test:bad"), mode="default", allow=(f"Bash({self.bin}/tokwisp run -- npm run test:bad)",))
        self.shortened(got[0], is_error=True)

    def test_a_deny_flag_holds_by_default_and_wrapping_gets_around_it(self):
        got, _ = self.claude(bash("npm test"), deny=("Bash(npm test)",))
        self.assertTrue(got[0][1])
        self.assertIn("has been denied", got[0][0])
        # The reason why wrapping is off by default. If this fails, Claude Code or TokWisp closed the hole and the warnings in the documentation can go.
        self.tw("config", "set", "wrap", "auto")
        got, _ = self.claude(bash("npm test"), deny=("Bash(npm test)",))
        self.shortened(got[0])

    def test_disabled_changes_nothing(self):
        self.tw("config", "set", "wrap", "always")
        self.tw("disable")
        got, request = self.claude(bash("npm test"), bash("npm run test:bad"))
        for text, _ in got: self.assertIn(LONG, text)
        self.assertNotIn("TokWisp", request)
        self.tw("enable")
        self.env["TOKWISP_DISABLE"] = "1"
        got, request = self.claude(bash("npm test"))
        self.assertIn(LONG, got[0][0])
        self.assertNotIn("TokWisp", request)


if __name__ == "__main__": unittest.main(verbosity=2)
