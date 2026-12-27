"""Loads the tasks, sets up a repository, applies a reference solution and grades the result.

A task is one text file in cases/. A line "-- NAME --" starts a section:
  task.json          {"category", "own": the project's own test command, "broken": true if nothing can run at the start}
  prompt             what the agent is asked; a line "----" separates the requests of a long session
  repo/PATH          a file the agent gets
  hidden/goal*.EXT   a test that has to pass afterwards and fails on the untouched repository
  hidden/keep*.EXT   a test of behaviour that worked before and must still work (a failure is a regression)
  solution/PATH      reference solution, whole file; edit/PATH holds search and replace blocks instead
  right/PATH         another correct answer, as edit blocks, on top of the reference solution; it must pass
  wrong/PATH         a tempting wrong answer, as edit blocks, on top of the untouched repository; it must not pass
Whatever has to be generated or graded by code is in special.py, under the name of the task."""
import json, os, re, shutil, subprocess, sys, tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
PYTHON = shutil.which("python3.12") or "/usr/local/bin/python3.12"
TOOLCHAIN = HERE / "toolchain/node_modules"
SECTION = re.compile(r"^-- (\S+) --\n", re.M)
EDIT = re.compile(r"^<<<<\n(.*?)^====\n(.*?)^>>>>$", re.M | re.S)


def tool_env(home):
    """Offline, and every cache in a folder of its own, for the agent and for the grader."""
    home = Path(home)
    env = {"CARGO_HOME": home / "cargo", "CARGO_NET_OFFLINE": "true", "CARGO_TERM_COLOR": "never", "npm_config_cache": home / "npm", "npm_config_userconfig": home / "npmrc", "npm_config_offline": "true", "npm_config_audit": "false",
           "npm_config_fund": "false", "npm_config_update_notifier": "false", "PIP_CACHE_DIR": home / "pip", "PIP_DISABLE_PIP_VERSION_CHECK": "1", "PIP_NO_INDEX": "1", "PIP_CONFIG_FILE": "/dev/null", "GIT_CONFIG_GLOBAL": "/dev/null", "PYTHONDONTWRITEBYTECODE": "1", "NO_COLOR": "1"}
    if Path("/Library/Developer/CommandLineTools").exists(): env["DEVELOPER_DIR"] = "/Library/Developer/CommandLineTools"
    return {k: str(v) for k, v in env.items()}


class Failed(Exception): pass
class Broken(Exception): """The benchmark itself is wrong, not the graded work."""


class Task:
    def __init__(self, path):
        parts = SECTION.split(path.read_text())
        self.id, self.parts = path.stem, dict(zip(parts[1::2], parts[2::2]))
        self.meta = json.loads(self.parts["task.json"])
        self.category, self.prompts = self.meta["category"], [p.strip() for p in self.parts["prompt"].split("\n----\n")]

    def files(self, kind): return {k.split("/", 1)[1]: v for k, v in self.parts.items() if k.startswith(kind + "/")}

    def hook(self, name):
        import special
        return getattr(special, f"{name}_{self.id.replace('-', '_')}", None)

    def setup(self, work):
        write(work, self.files("repo"))
        if self.hook("setup"): self.hook("setup")(work)
        if self.meta.get("toolchain"): copy_tree(TOOLCHAIN, work / "node_modules")
        write(work, {".gitignore": "node_modules/\n.venv/\ntarget/\n__pycache__/\n"})
        # git's background clean-up would change files while they are copied
        config = {"user.name": "bench", "user.email": "bench@localhost", "maintenance.auto": "false", "gc.auto": "0"}
        for args in (["init", "-q", "-b", "main"], *(["config", k, v] for k, v in config.items()), ["add", "-A"], ["commit", "-qm", "Initial import"]):
            subprocess.run(["git", *args], cwd=work, check=True, capture_output=True, env={**os.environ, **tool_env(work)})

    def solve(self, work):
        write(work, self.files("solution"))
        self._edit(work, "edit")
        if self.hook("solve"): self.hook("solve")(work)

    def solve_wrong(self, work): self._edit(work, "wrong")

    def solve_right(self, work): self.solve(work); self._edit(work, "right")

    def _edit(self, work, kind):
        for name, text in self.files(kind).items():
            source = (work / name).read_text()
            for old, new in EDIT.findall(text):
                old, new = old[:-1], new[:-1]
                if source.count(old) != 1: raise Broken(f"{self.id}: {kind}/{name}: found {source.count(old)} times: {old!r}")
                source = source.replace(old, new)
            (work / name).write_text(source)

    def grade(self, work):
        """{"pass", "regression", "checks": {name: null or the reason}}. Works on a copy; hidden tests never enter the agent's folder."""
        with tempfile.TemporaryDirectory(prefix="twgrade-") as top:
            top = Path(top).resolve()
            copy = top / "project"
            copy_tree(work, copy)
            run = Runner(copy, top)
            todo = [("own tests", lambda: run(self.meta["own"]))] if self.meta.get("own") else []
            todo += [(Path(n).stem, lambda n=n, text=text: hidden(run, copy, n, text)) for n, text in sorted(self.files("hidden").items())]
            if self.hook("checks"): todo += [(name, lambda f=f: f(copy, run)) for name, f in self.hook("checks")(self).items()]
            checks = {}
            for name, f in todo:
                try: f(); checks[name] = None
                except Broken: raise
                except Exception as e: checks[name] = (str(e) if isinstance(e, (Failed, AssertionError)) else repr(e))[:400] or type(e).__name__
        lost = any(why for name, why in checks.items() if name.startswith("keep"))
        return {"pass": not any(checks.values()), "regression": lost, "checks": checks}


class Runner:
    """Runs a command in the graded copy. On macOS it can write only there and has no network, because it runs code an agent wrote."""
    def __init__(self, cwd, top):
        self.cwd, self.box = cwd, []
        self.env = {**os.environ, **tool_env(top / "home"), "TMPDIR": str(top), "PYTHONPATH": str(cwd)}
        if sys.platform == "darwin":
            rules = f'(version 1)(allow default)(deny network-outbound (remote ip))(deny file-write*)(allow file-write* (subpath "{top}") (subpath "/dev"))'
            self.box = ["sandbox-exec", "-p", rules]

    def __call__(self, command, timeout=120):
        shell = ["/bin/sh", "-c", command] if isinstance(command, str) else list(map(str, command))
        try: r = subprocess.run(self.box + shell, cwd=self.cwd, env=self.env, stdin=subprocess.DEVNULL, capture_output=True, text=True, errors="replace", timeout=timeout)
        except subprocess.TimeoutExpired: raise Failed(f"timed out after {timeout}s: {command}")
        if r.returncode:
            lines = [l.strip() for l in (r.stderr + "\n" + r.stdout).splitlines() if l.strip()]
            key = [l for l in lines if re.search(r"error|panicked|not ok|\bFAIL|✖", l, re.I)]
            raise Failed(f"exit {r.returncode}: " + " | ".join((key or lines)[:4]))
        return r.stdout


def hidden(run, copy, name, text):
    kind = Path(name).suffix
    if kind == ".rs":
        write(copy, {f"tests/bench_{name}": text})
        return run(["cargo", "test", "-q", "--test", f"bench_{Path(name).stem}"])
    write(copy, {f"bench_hidden/{name}": text})
    if kind == ".ts": run([copy / "node_modules/.bin/tsc", "-p", "tsconfig.json", "--noEmit"])
    run([PYTHON if kind == ".py" else "node", f"bench_hidden/{name}"])


def write(root, files):
    for name, text in files.items():
        path = Path(root) / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text)


def copy_tree(source, target):
    """Clones on APFS, copies elsewhere. Links stay links."""
    if sys.platform == "darwin" and subprocess.run(["cp", "-Rc", str(source), str(target)], capture_output=True).returncode == 0: return
    shutil.rmtree(target, ignore_errors=True)
    shutil.copytree(source, target, symlinks=True, dirs_exist_ok=True)


def tasks(only=None):
    found = [Task(p) for p in sorted((HERE / "cases").glob("*.txt"))]
    if only:
        unknown = set(only) - {t.id for t in found}
        if unknown: raise SystemExit(f"unknown task: {', '.join(sorted(unknown))}")
        found = [t for t in found if t.id in only]
    return found
