#!/usr/bin/env python3
"""Turns the finished runs into a table and into benchmarks/results/agent.json for the website and the dashboard.

  python3 benchmarks/agent/report.py [--runs FILE] [--model ID] [--out FILE]

The shape of the JSON is described in benchmarks/README.md."""
import argparse, json, random, sys, time
from pathlib import Path
from statistics import mean, median, quantiles

HERE = Path(__file__).resolve().parent
ORDER = ["none", "ponytail", "tokwisp-safe", "tokwisp-balanced", "tokwisp-aggressive", "tokwisp-extreme", "tokwisp-auto"]
METRICS = {"cost_usd": lambda r: r["cost_usd"], "context_tokens": lambda r: r["context_tokens"], "output_tokens": lambda r: r["tokens"]["output"], "input_tokens": lambda r: r["tokens"]["input"], "cache_read_tokens": lambda r: r["tokens"]["cache_read"],
           "cache_write_tokens": lambda r: r["tokens"]["cache_write"], "turns": lambda r: r["turns"], "tool_calls": lambda r: r["tool_calls"], "seconds": lambda r: r["seconds"]}
# A run that was cut off at the time limit used fewer tokens only because it was cut off, so nothing but its time and its failure counts.
METRICS = {name: f if name == "seconds" else (lambda r, f=f: None if r["timed_out"] else f(r)) for name, f in METRICS.items()}
COMPARED = ["cost_usd", "context_tokens", "output_tokens", "turns", "tool_calls", "seconds"]
percent = lambda ratio: round((ratio - 1) * 100, 1)


def interval(pairs, statistic, rounds=10000):
    """95% bootstrap interval. Whole tasks are drawn, because runs of the same task are not independent."""
    r = random.Random(1)
    got = sorted(statistic([pairs[r.randrange(len(pairs))] for _ in pairs]) for _ in range(rounds))
    return [round(got[int(rounds * 0.025)], 1), round(got[int(rounds * 0.975) - 1], 1)]


def by_task(rows, value):
    """The mean of each task over its repetitions."""
    found = {}
    for r in rows:
        if value(r) is not None: found.setdefault(r["task"], []).append(value(r))
    return {t: mean(v) for t, v in found.items()}


def compare(rows, base):
    result = {"tasks": len({r["task"] for r in rows} & {r["task"] for r in base})}
    for name in COMPARED:
        ours, theirs = by_task(rows, METRICS[name]), by_task(base, METRICS[name])
        pairs = [(ours[t], theirs[t]) for t in sorted(ours.keys() & theirs.keys()) if theirs[t] > 0]
        middle, total = (lambda p: percent(median(a / b for a, b in p))), (lambda p: percent(sum(a for a, _ in p) / sum(b for _, b in p)))
        result[name] = pairs and {"pairs": len(pairs), "median_change_percent": middle(pairs), "median_ci95": interval(pairs, middle), "total_change_percent": total(pairs), "total_ci95": interval(pairs, total),
                                  "lower": sum(a < b for a, b in pairs), "higher": sum(a > b for a, b in pairs)} or None
    ours, theirs = by_task(rows, lambda r: int(r["pass"])), by_task(base, lambda r: int(r["pass"]))
    pairs = [(ours[t], theirs[t]) for t in sorted(ours.keys() & theirs.keys())]
    points = lambda p: round(mean(a - b for a, b in p) * 100, 1)
    result["pass_rate"] = pairs and {"change_points": points(pairs), "ci95": interval(pairs, points)} or None
    return result


def spread(values):
    if not values: return None
    q = quantiles(values, n=4, method="inclusive") if len(values) > 1 else [values[0]] * 3
    digits = 4 if max(values) < 100 else 0
    return {"median": round(q[1], digits), "q1": round(q[0], digits), "q3": round(q[2], digits), "min": round(min(values), digits), "max": round(max(values), digits), "sum": round(sum(values), digits)}


def build(rows):
    names = sorted({r["arm"] for r in rows}, key=ORDER.index)
    group = {n: [r for r in rows if r["arm"] == n] for n in names}
    base, arms, losses = group.get("none", []), [], []
    for name in names:
        mine = group[name]
        costs, passed = [r["cost_usd"] for r in mine if r["cost_usd"] is not None], sum(r["pass"] for r in mine)
        own = [r["tokwisp"] for r in mine if r.get("tokwisp") and "error" not in r["tokwisp"]]
        arms.append({"id": name, "plugin_version": next((r["plugin_version"] for r in mine if r["plugin_version"]), None), "runs": len(mine), "tasks": len({r["task"] for r in mine}), "passed": passed, "pass_rate": round(passed / len(mine), 4),
                     "regressions": sum(r["regression"] for r in mine), "timed_out": sum(r["timed_out"] for r in mine), "over_budget": sum(r["over_budget"] for r in mine), "runs_without_cost": len(mine) - len(costs),
                     "cost_per_solved_usd": round(sum(costs) / passed, 4) if passed and len(costs) == len(mine) else None, "metrics": {m: spread([v for v in map(f, mine) if v is not None]) for m, f in METRICS.items()},
                     "versus_none": compare(mine, base) if name != "none" and base else None,
                     "tokwisp": {k: sum(o.get(k) or 0 for o in own) for k in ("events", "original", "optimized", "overhead", "net", "expansions")} | {"runs": len(own), "runs_with_error": sum("error" in (r.get("tokwisp") or {}) for r in mine)} if name.startswith("tokwisp") else None})
        if name == "none": continue
        for metric in ("cost_usd", "context_tokens"):
            ours, theirs = by_task(mine, METRICS[metric]), by_task(base, METRICS[metric])
            losses += [{"arm": name, "task": t, "metric": metric, "change_percent": percent(ours[t] / theirs[t])} for t in sorted(ours.keys() & theirs.keys()) if theirs[t] and ours[t] > theirs[t]]
        ours, theirs = by_task(mine, lambda r: int(r["pass"])), by_task(base, lambda r: int(r["pass"]))
        losses += [{"arm": name, "task": t, "metric": "pass", "change_percent": round((ours[t] - theirs[t]) * 100, 1)} for t in sorted(ours.keys() & theirs.keys()) if ours[t] < theirs[t]]
    tasks = {r["task"]: r["category"] for r in rows}
    per_task = [{"task": t, "category": c, "arms": {n: {"runs": len(m), "passed": sum(r["pass"] for r in m), **{k: round(mean(v), 4) if v else None for k in ("cost_usd", "context_tokens", "turns", "seconds") for v in [[x for x in map(METRICS[k], m) if x is not None]]}}
                 for n in names if (m := [r for r in group[n] if r["task"] == t])}} for t, c in sorted(tasks.items())]
    return {"kind": "agent", "schema": 1, "generated": time.strftime("%Y-%m-%d", time.gmtime(max(r["at"] for r in rows))), "model": sorted({r["model"] for r in rows}), "effort": sorted({str(r["effort"] or "default") for r in rows}),
            "claude_code": sorted({str(r["claude_code"]) for r in rows}), "tokwisp_config": next((r["tokwisp_config"] for r in rows if r["tokwisp_config"] is not None), None), "cost_label": "API-equivalent estimate reported by Claude Code", "arms": arms, "tasks": per_task, "losses": losses, "runs": rows}


def table(data):
    lines = [f"Model {', '.join(data['model'])}, effort {', '.join(data['effort'])}, Claude Code {', '.join(data['claude_code'])}. Changes are against `none` on the same tasks, with 95% intervals. Negative is less.", "",
             "| Arm | Passed | Regressions | Median cost | Total cost | Total context tokens | Total output tokens | Turns | Time | Tasks that cost more |", "|---|---|---|---|---|---|---|---|---|---|"]
    for a in data["arms"]:
        cut = "".join(f", {a[k]} {text}" for k, text in (("timed_out", "timed out"), ("over_budget", "over budget")) if a[k])
        v = a["versus_none"]
        cell = lambda m: f"{v[m]['total_change_percent']:+.1f}% [{v[m]['total_ci95'][0]:+.1f}, {v[m]['total_ci95'][1]:+.1f}]" if v and v[m] else "-"
        lines.append(f"| {a['id']} | {a['passed']}/{a['runs']}{cut} | {a['regressions']} | {f'''${a['metrics']['cost_usd']['median']:.3f}''' if a['metrics']['cost_usd'] else '-'} | {' | '.join(map(cell, ('cost_usd', 'context_tokens', 'output_tokens', 'turns', 'seconds')))} | {v['cost_usd']['higher'] if v and v['cost_usd'] else '-'} |")
    lost, unit = data["losses"], {"cost_usd": "cost", "context_tokens": "context tokens"}
    if lost: lines += ["", "Worse than `none`:", "", *(f"- {l['arm']}, {l['task']}: " + ("solved less often" if l["metric"] == "pass" else f"{unit[l['metric']]} {l['change_percent']:+.1f}%") for l in lost)]
    return "\n".join(lines)


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--runs", type=Path, default=HERE / "work/runs.jsonl"); p.add_argument("--model", help="only runs with this model"); p.add_argument("--out", type=Path, default=HERE.parent / "results/agent.json")
    a = p.parse_args()
    rows = [json.loads(l) for l in a.runs.read_text().splitlines() if l.strip()] if a.runs.exists() else []
    rows = [r for r in rows if not a.model or r["model"] == a.model]
    if not rows: sys.exit("no finished runs")
    if len({(r["model"], r["effort"]) for r in rows}) > 1: sys.exit("the runs were made with different models or effort levels; choose one with --model or use one --runs file each")
    if len({json.dumps(r["tokwisp_config"], sort_keys=True) for r in rows if r["tokwisp_config"] is not None}) > 1: sys.exit("the runs were made with different --tokwisp-config settings; use one --runs file each")
    data = build(rows)
    a.out.parent.mkdir(parents=True, exist_ok=True)
    a.out.write_text(json.dumps(data, ensure_ascii=False, indent=1) + "\n")
    print(table(data) + f"\n\nWritten to {a.out}")


if __name__ == "__main__": main()
