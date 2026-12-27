#!/usr/bin/env python3
"""Checks the graders without any model call: for every task the reference solution must pass, the untouched
repository must fail without counting as a regression, and where there is another right answer or a tempting wrong one, it must pass or fail.

  python3 benchmarks/tasks/validate.py [--only id,id] [-v]"""
import argparse, sys, tempfile, time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from engine import TOOLCHAIN, tasks


def attempt(job):
    task, kind = job
    with tempfile.TemporaryDirectory(prefix="twtask-") as top:
        work = Path(top).resolve() / "project"
        work.mkdir()
        task.setup(work)
        if kind == "solution": task.solve(work)
        if kind == "right": task.solve_right(work)
        if kind == "wrong": task.solve_wrong(work)
        result = task.grade(work)
    ok = result["pass"] if kind in ("solution", "right") else not result["pass"]
    if kind == "untouched" and not task.meta.get("broken"): ok = ok and not result["regression"]
    return task.id, kind, ok, result


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--only"); p.add_argument("-v", action="store_true", help="print every check"); p.add_argument("--jobs", type=int, default=8)
    a = p.parse_args()
    if not TOOLCHAIN.exists(): raise SystemExit("Run once: npm ci --prefix benchmarks/tasks/toolchain")
    began, todo = time.time(), tasks(a.only and a.only.split(","))
    jobs = [(t, kind) for t in todo for kind in ("solution", "untouched", "right", "wrong") if kind in ("solution", "untouched") or t.files(kind)]
    bad = 0
    with ThreadPoolExecutor(a.jobs) as pool:
        for name, kind, ok, result in pool.map(attempt, jobs):
            bad += not ok
            if a.v or not ok:
                print(f"{'ok ' if ok else 'BAD'} {name:26}{kind:10}")
                for check, why in result["checks"].items(): print(f"      {check}: {'pass' if why is None else 'fail: ' + why}")
    print(f"{len(todo)} tasks, {len(jobs)} checks of the graders, {bad} wrong, {time.time() - began:.0f} s")
    sys.exit(bool(bad))


if __name__ == "__main__": main()
