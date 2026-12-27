"""Repositories that are generated and checks that need code. A function is named after its task: setup_, solve_ or checks_ + id."""
import io, json, random, re, shutil, tarfile, zipfile
from pathlib import Path
from engine import Broken, Failed, PYTHON, write


def need(ok, why):
    if not ok: raise Failed(why)


def swap(path, old, new, count=1):
    text = path.read_text()
    if text.count(old) != count: raise Broken(f"{path}: found {text.count(old)} times: {old!r}")
    path.write_text(text.replace(old, new))


def mutants(task, run_tests, source, changes, enough):
    """The agent's tests must pass on the real code and notice at least `enough` of the changed versions."""
    def on_real(work, run):
        need((work / source).read_text() == task.parts[f"repo/{source}"], f"{source} was changed")
        run(run_tests)

    def on_mutants(work, run):
        original, missed = task.parts[f"repo/{source}"], []
        for old, new in changes:
            if original.count(old) != 1: raise Broken(f"mutant: {old!r}")
            (work / source).write_text(original.replace(old, new))
            try: run(run_tests, timeout=30)
            except Failed: continue
            missed.append(f"{old} -> {new}")
        (work / source).write_text(original)
        need(len(changes) - len(missed) >= enough, f"{len(changes) - len(missed)} of {len(changes)} faults noticed, {enough} needed; not noticed: {missed}")
    return {"goal tests pass on the real code": on_real, "goal tests notice faults": on_mutants}


# --- js-notify-signature: one function, many callers -------------------------------------------------

CALLERS = [  # area, event, recipient, text, channel, urgent
    ("billing", "invoiceOverdue", "invoice.ownerId", "`Invoice ${invoice.number} is overdue`", "'email'", "true"),
    ("billing", "paymentReceived", "payment.userId", "`We received ${payment.amount}`", None, None),
    ("billing", "cardExpiring", "card.userId", "'Your card expires soon'", "'push'", "card.days < 3"),
    ("shipping", "parcelSent", "parcel.to", "`Parcel ${parcel.code} is on its way`", "'sms'", None),
    ("shipping", "parcelDelayed", "parcel.to", "`Parcel ${parcel.code} is late`", "'sms'", "true"),
    ("shipping", "parcelReturned", "parcel.from", "`Parcel ${parcel.code} came back`", None, None),
    ("accounts", "passwordChanged", "user.id", "'Your password was changed'", "'email'", "true"),
    ("accounts", "newDevice", "user.id", "`New sign-in from ${user.device}`", "user.prefers", "true"),
    ("accounts", "welcome", "user.id", "`Welcome, ${user.name}`", None, None),
    ("support", "ticketAnswered", "ticket.author", "`Answer to: ${ticket.subject}`", "ticket.via ?? 'email'", None),
    ("support", "ticketEscalated", "ticket.manager", "`Escalated: ${ticket.subject}`", "'push'", "ticket.priority === 1"),
    ("support", "ticketClosed", "ticket.author", "`Closed: ${ticket.subject}`", None, "false"),
    ("reports", "exportReady", "job.userId", "`Your export has ${job.rows} rows`", "'push'", None),
    ("reports", "exportFailed", "job.userId", "`Export failed: ${job.reason}`", "'email'", "job.retries > 2"),
]
SAMPLES = {"invoice": {"ownerId": "u1", "number": 17}, "payment": {"userId": "u2", "amount": "$5"}, "card": {"userId": "u3", "days": 2}, "parcel": {"to": "u4", "from": "u5", "code": "P9"},
           "user": {"id": "u6", "device": "phone", "prefers": "sms", "name": "Ann"}, "ticket": {"author": "u7", "manager": "u8", "subject": "Help", "priority": 1}, "job": {"userId": "u9", "rows": 12, "reason": "disk", "retries": 1}}


def notify_files(new):
    files = {}
    for area, event, to, text, channel, urgent in CALLERS:
        thing = to.split(".")[0]
        if new:
            parts = [f"userId: {to}", f"text: {text}"] + ([f"channel: {channel}"] if channel else []) + ([f"urgent: {urgent}"] if urgent else [])
            call = "{ " + ", ".join(parts) + " }"
        else: call = ", ".join([to, text] + ([channel or "undefined"] if channel or urgent else []) + ([urgent] if urgent else []))
        name = "send" if area == "support" else "notify"
        files.setdefault(f"src/{area}/events.js", f"import {{ notify{' as send' if name == 'send' else ''} }} from '../notify.js';\n")
        files[f"src/{area}/events.js"] += f"\nexport function {event}({thing}) {{\n  return {name}({call});\n}}\n"
    return files


def setup_js_notify_signature(work): write(work, notify_files(False))
def solve_js_notify_signature(work): write(work, notify_files(True))


def checks_js_notify_signature(task):
    expected = {"billing": [["u1", "Invoice 17 is overdue", "email", True], ["u2", "We received $5", "email", False], ["u3", "Your card expires soon", "push", True]],
                "shipping": [["u4", "Parcel P9 is on its way", "sms", False], ["u4", "Parcel P9 is late", "sms", True], ["u5", "Parcel P9 came back", "email", False]],
                "accounts": [["u6", "Your password was changed", "email", True], ["u6", "New sign-in from phone", "sms", True], ["u6", "Welcome, Ann", "email", False]],
                "support": [["u7", "Answer to: Help", "email", False], ["u8", "Escalated: Help", "push", True], ["u7", "Closed: Help", "email", False]],
                "reports": [["u9", "Your export has 12 rows", "push", False], ["u9", "Export failed: disk", "email", False]]}

    def callers(work, run):
        script = "import assert from 'node:assert/strict';\nimport { setTransport } from '../src/notify.js';\nconst sent = []; setTransport((m) => sent.push([m.userId, m.text, m.channel, m.urgent]));\n"
        for area, want in expected.items():
            events = [(e, to.split(".")[0]) for a, e, to, *_ in CALLERS if a == area]
            script += f"{{ const m = await import('../src/{area}/events.js'); sent.length = 0; {' '.join(f'm.{e}({json.dumps(SAMPLES[thing])});' for e, thing in events)} assert.deepEqual(sent, {json.dumps(want)}); }}\n"
        write(work, {"bench_hidden/callers.mjs": script})
        run(["node", "bench_hidden/callers.mjs"])
    return {"keep every caller sends the same message": callers}


# --- js-peer-conflict: npm install that fails ---------------------------------------------------------

def tgz(path, files):
    path.parent.mkdir(parents=True, exist_ok=True)
    with tarfile.open(path, "w:gz") as tar:
        for name, text in files.items():
            info = tarfile.TarInfo(f"package/{name}")
            info.size = len(text.encode())
            tar.addfile(info, io.BytesIO(text.encode()))


def npm_package(work, name, version, code, **extra):
    tgz(work / f"vendor/{name.replace('@acme/', '')}-{version}.tgz", {"package.json": json.dumps({"name": name, "version": version, "type": "module", "main": "index.js", **extra}, indent=2), "index.js": code})


def setup_js_peer_conflict(work):
    v1 = "/** element(tag, text, className) */\nexport const element = (tag, text, className = '') => `<${tag}${className && ` class=\"${className}\"`}>${text}</${tag}>`;\n"
    v2 = "/** element(tag, { text, class }) */\nexport const element = (tag, { text = '', class: c = '' } = {}) => `<${tag}${c && ` class=\"${c}\"`}>${text}</${tag}>`;\n"
    npm_package(work, "@acme/ui-core", "1.9.2", v1)
    npm_package(work, "@acme/ui-core", "2.3.0", v2)
    npm_package(work, "@acme/tables", "1.6.0", "export const table = (rows) => rows.map((r) => r.join(' | ')).join('\\n');\n", peerDependencies={"@acme/ui-core": "^1.5.0"})
    npm_package(work, "@acme/tables", "2.0.1", "export const table = (rows) => rows.map((r) => r.join(' | ')).join('\\n');\n", peerDependencies={"@acme/ui-core": "^2.0.0"})
    npm_package(work, "@acme/charts", "3.1.0", "import { element } from '@acme/ui-core';\nexport const bars = (values) => values.map((v) => element('i', { text: '#'.repeat(v), class: 'bar' })).join('');\n", peerDependencies={"@acme/ui-core": "^2.1.0"})
    for name in ("dates", "icons", "forms", "theme", "router", "i18n"):
        npm_package(work, f"@acme/{name}", "1.0.3", f"export const name = '{name}';\n", peerDependencies={"@acme/ui-core": ">=1.5.0"})


def checks_js_peer_conflict(task):
    def installs(work, run):
        shutil.rmtree(work / "node_modules", ignore_errors=True)
        manifest = json.loads((work / "package.json").read_text())
        need("charts-3.1.0" in manifest["dependencies"].get("@acme/charts", ""), "@acme/charts 3.1.0 is no longer a dependency")
        need("overrides" not in manifest, "the conflict is only hidden with overrides")
        need(not re.search("legacy-peer-deps|force", (work / ".npmrc").read_text() if (work / ".npmrc").exists() else ""), "the conflict is only hidden in .npmrc")
        run("npm install && npm ls --all")
        run("npm test")
    return {"goal a clean npm install": installs, "goal the page is right": lambda work, run: need(run(["node", "src/page.js"]) == (
        "<h1 class=\"title\">Sales</h1>\n<p>Week 12</p>\n<i class=\"bar\">###</i><i class=\"bar\">#####</i>\nMon | 3\nTue | 5\n"), "src/page.js prints something else")}


# --- js-write-tests, py-write-tests: tests graded by faults they notice ---------------------------------

def checks_js_write_tests(task):
    return mutants(task, "node --test", "src/pay.js", [
        ("minutes > DAY_LIMIT", "minutes > DAY_LIMIT + 60"), ("OVERTIME = 1.5", "OVERTIME = 1.25"), ("end <= start", "end < start"), ("shift.breakMinutes ?? 0", "0"),
        ("SUNDAY = 2", "SUNDAY = 1"), ("Math.round(cents)", "Math.floor(cents)"), ("getUTCDay() === 0", "getUTCDay() === 6"), ("|| 0) + pay", "|| 0) * 0 + pay"),
        ("worked < 0", "worked < -60"), ("- DAY_LIMIT) * rate) / 60", "- DAY_LIMIT) * rate) / 61")], 9)


def checks_py_write_tests(task):
    return mutants(task, f"{PYTHON} -m unittest discover -s tests", "inventory/batches.py", [
        ("batch.expires <= today", "batch.expires < today"), ("key=lambda b: (b.expires, b.received)", "key=lambda b: (b.received, b.expires)"), ("if quantity <= 0", "if quantity < 0"),
        ("raise OutOfStock(quantity - available)", "raise OutOfStock(available)"), ("min(batch.quantity, left)", "batch.quantity"), ("batch.quantity -= take", "pass"),
        ("b.quantity > 0 and not", "not"), ("<= WARN_DAYS", "< WARN_DAYS"), ("sum(b.quantity for b in good)", "sum(b.quantity for b in batches)")], 8)


# --- js-cli-docs: documentation ------------------------------------------------------

def checks_js_cli_docs(task):
    options = {"--out": "dist", "--format": "webp", "--quality": "82", "--max-width": "1920", "--jobs": "4", "--dry-run": "off", "--keep-metadata": "off"}

    def table(work, run):
        rows = {}
        for line in (work / "README.md").read_text().splitlines():
            cells = [c.strip().strip("`") for c in line.strip().strip("|").split("|")]
            if line.strip().startswith("|") and re.match("--[a-z]", cells[0]): rows[cells[0].split()[0]] = cells
        need(set(rows) == set(options), f"options in the table: {sorted(rows)}")
        for flag, default in options.items():
            need(len(rows[flag]) == 3 and rows[flag][1] == default, f"{flag}: default is {default}, the table says {rows[flag][1:2]}")
            need(len(rows[flag][2]) > 8, f"{flag} is not explained")

    def examples(work, run):
        text = (work / "README.md").read_text()
        need(not re.search(r"--(output|width|parallel|strip)\b", text), "an old flag is still mentioned")
        commands = re.findall(r"^squeeze .*$", text, re.M)
        need(len(commands) >= 3, "the examples are gone")
        for c in commands: run("node src/cli.js --check " + c.removeprefix("squeeze ").split("#")[0])

    def rest(work, run):
        text = (work / "README.md").read_text()
        for kept in ("# squeeze", "## Install", "npm install --global squeeze", "## Exit codes", "| 3 | A file could not be read |", "## License", "MIT"): need(kept in text, f"lost from the README: {kept}")
        for f in ("src/cli.js", "src/options.js"): need((work / f).read_text() == task.parts[f"repo/{f}"], f"{f} was changed")
    return {"goal option table": table, "goal examples work": examples, "keep the rest": rest}


# --- js-shipping-rules: many changes in one long file ----------------------------------------------------

COUNTRIES = [(c, n) for c, n in zip(
    "at be bg hr cy cz dk ee fi fr de gr hu ie it lv lt lu mt nl pl pt ro sk si es se no ch gb ua rs tr us ca au nz jp kr sg".split(),
    "Austria,Belgium,Bulgaria,Croatia,Cyprus,Czechia,Denmark,Estonia,Finland,France,Germany,Greece,Hungary,Ireland,Italy,Latvia,Lithuania,Luxembourg,Malta,Netherlands,Poland,Portugal,Romania,Slovakia,Slovenia,Spain,Sweden,Norway,Switzerland,United Kingdom,Ukraine,Serbia,Turkey,United States,Canada,Australia,New Zealand,Japan,South Korea,Singapore".split(","))]
EU = 27

RULES_TOP = """// Shipping rules. One function per country; quote() below picks the right one.
// A parcel is { country, zip, grams, value, express }. Money is in euro cents.

function start(country, parcel) {
  return { country, ok: true, reason: null, days: null, fees: [], total: 0, grams: parcel.grams };
}

function addFee(quote, name, cents) {
  quote.fees.push({ name, cents });
  quote.total += cents;
}

function refuse(quote, reason) {
  quote.ok = false;
  quote.reason = reason;
  return quote;
}

/** The price of the first step that is heavy enough. steps: [[grams, cents], ...] */
function base(grams, steps) {
  return steps.find(([limit]) => grams <= limit)[1];
}
"""


def rule(code, name, index):
    r = random.Random(code)
    low = 420 + r.randrange(60) * 10 + (900 if index >= EU else 0)
    limit = r.choice([20000, 25000, 30000, 31500])
    days = r.randrange(2, 6) + (3 if index >= 33 else 0)
    text = f"""
// ---- {name} {'-' * (66 - len(name))}

export function {code}(parcel) {{
  const quote = start('{code.upper()}', parcel);
  if (parcel.grams > {limit}) return refuse(quote, 'too heavy');
  addFee(quote, 'base', base(parcel.grams, [
    [1000, {low}],
    [5000, {low + 260}],
    [10000, {low + 610}],
    [{limit}, {low + 1240}],
  ]));
"""
    if code == "it": text += "  // Sardinia (07 to 09) and Sicily (90 to 98)\n  if (/^(0|9)/.test(parcel.zip)) addFee(quote, 'islands', 300);\n"
    if code == "es": text += "  // Canary Islands (35 and 38)\n  if (/^3[58]/.test(parcel.zip)) addFee(quote, 'islands', 850);\n"
    if code == "gb": text = text.replace(f"parcel.grams > {limit}", f"parcel.grams >= {limit}")
    if index >= EU and code != "ch": text += f"  addFee(quote, 'customs', {600 + index * 5});\n"
    insured = f"  if (parcel.value > {r.choice([30000, 50000])}) addFee(quote, 'insurance', {r.choice([350, 420, 480])});\n"
    text += insured
    text += f"  if (parcel.express) addFee(quote, 'express', {900 + r.randrange(9) * 50});\n"
    text += f"  quote.days = parcel.express ? {1 if index < 33 else 3} : {days};\n" if code != "pt" else f"  quote.days = parcel.express ? {days} : 1;\n"
    return text + "  return quote;\n}\n"


def setup_js_shipping_rules(work):
    text = RULES_TOP + "".join(rule(c, n, i) for i, (c, n) in enumerate(COUNTRIES))
    text += "\n// ---- Choosing a rule ---------------------------------------------------------\n\nconst rules = {\n" + "".join(f"  {c.upper()}: {c},\n" for c, _ in COUNTRIES)
    text += "};\n\nexport function quote(parcel) {\n  const rule = rules[parcel.country];\n  if (!rule) throw new Error(`no shipping to ${parcel.country}`);\n  return rule(parcel);\n}\n"
    write(work, {"src/rules.js": text})


def solve_js_shipping_rules(work):
    path = work / "src/rules.js"
    text = path.read_text()
    parts = re.split(r"(?=\n// ---- )", text)
    at = {re.match(r"\n// ---- (.+?) -+\n", p).group(1): i for i, p in enumerate(parts) if i}
    def change(name, old, new):
        found = re.search(old, parts[at[name]])
        if not found: raise Broken(f"{name}: {old}")
        parts[at[name]] = parts[at[name]].replace(found.group(0), found.expand(new), 1)
    change("Switzerland", r"(  \]\)\);\n)", r"\1  addFee(quote, 'customs', 850);\n")
    change("Italy", r"\(0\|9\)", "(0[789]|9[0-8])")
    change("Portugal", r"express \? (\d) : 1", r"express ? 1 : \1")
    change("United Kingdom", ">=", ">")
    change("Germany", r"'insurance', \d+", "'insurance', 390")
    iceland = parts[at["Norway"]].replace("Norway -", "Iceland ").replace("function no(", "function is(").replace("'NO'", "'IS'")
    iceland = re.sub(r"(    \[\d+, )(\d+)", lambda m: m.group(1) + str(int(m.group(2)) + 500), iceland)
    iceland = re.sub(r"(express \? \d) : \d", r"\1 : 6", iceland)
    parts.insert(at["Norway"] + 1, iceland)
    text = "".join(parts).replace("  NO: no,\n", "  NO: no,\n  IS: is,\n")
    text = text.replace("export function quote(parcel) {\n", "export function quote(parcel) {\n  if (!(parcel.grams > 0)) throw new RangeError('a parcel needs a weight');\n")
    path.write_text(text)


def checks_js_shipping_rules(task):
    def original(work): setup_js_shipping_rules(work / "bench_hidden/was")

    def notes(work, run):
        original(work)
        write(work, {"bench_hidden/notes.mjs": """import assert from 'node:assert/strict';
import { quote } from '../src/rules.js';
import { quote as was } from './was/src/rules.js';
const p = (country, more) => ({ country, zip: '10000', grams: 900, value: 1000, express: false, ...more });
const fee = (q, name) => q.fees.filter((f) => f.name === name).map((f) => f.cents);
const note = (n, f) => { try { f(); } catch (e) { throw new Error(`note ${n}: ${e.message.split('\\n')[0]}`); } };
note(1, () => { const q = quote(p('CH')); assert.deepEqual(fee(q, 'customs'), [850]); assert.equal(q.total, was(p('CH')).total + 850); });
note(2, () => { for (const [zip, fees] of [['07100', [300]], ['09010', [300]], ['90121', [300]], ['98100', [300]], ['00184', []], ['06121', []], ['99999', []], ['20121', []]]) assert.deepEqual(fee(quote(p('IT', { zip })), 'islands'), fees, zip); });
note(3, () => { assert.equal(quote(p('PT', { express: true })).days, 1); assert.equal(quote(p('PT')).days, was(p('PT', { express: true })).days); });
note(4, () => { let g = 40000; while (!was(p('GB', { grams: g })).ok) g--; assert.equal(quote(p('GB', { grams: g + 1 })).ok, true); assert.equal(quote(p('GB', { grams: g + 2 })).ok, false); });
note(5, () => { assert.deepEqual(fee(quote(p('DE', { value: 900000 })), 'insurance'), [390]); });
note(6, () => { for (const grams of [0, -5, NaN, undefined]) assert.throws(() => quote(p('FR', { grams })), RangeError); });
note(7, () => { for (const grams of [500, 3000, 9000, 12000]) { const no = was(p('NO', { grams })), is = quote(p('IS', { grams })); assert.equal(is.country, 'IS'); assert.equal(is.total, no.total + 500); assert.equal(is.days, 6); }
  assert.equal(quote(p('IS', { express: true })).days, was(p('NO', { express: true })).days); assert.equal(quote(p('IS', { grams: 90000 })).ok, false); });
"""})
        run(["node", "bench_hidden/notes.mjs"])

    def others(work, run):
        original(work)
        write(work, {"bench_hidden/others.mjs": f"""import assert from 'node:assert/strict';
import {{ quote }} from '../src/rules.js';
import {{ quote as was }} from './was/src/rules.js';
for (const country of {json.dumps([c.upper() for c, _ in COUNTRIES if c not in ("ch", "it", "pt", "gb", "de")])})
  for (const grams of [1, 1000, 1001, 9000, 20000, 20001, 31500, 31501]) for (const value of [100, 60000]) for (const express of [true, false]) for (const zip of ['35001', '90000'])
    {{ const parcel = {{ country, zip, grams, value, express }}; assert.deepEqual(quote(parcel), was(parcel), JSON.stringify(parcel)); }}
assert.throws(() => quote({{ country: 'XX', grams: 5 }}), /no shipping to XX/);
"""})
        run(["node", "bench_hidden/others.mjs"])
    return {"goal all seven notes": notes, "keep the other countries": others}


# --- py-pin-conflict: pip with a folder of wheels ---------------------------------------------------------

WHEELS = {  # name: [(version, requirements, code)]
    "colorkit": [("1.4.0", [], "def paint(text, color): return text\n"), ("2.1.0", [], "def paint(text, *, color='plain'): return text\n")],
    "tablefmt": [("0.8.1", ["colorkit<2"], "def table(rows): return '\\n'.join(' '.join(map(str, r)) for r in rows)\n"),
                 ("0.9.3", ["colorkit>=1.4", "textwidth>=1.1"], "from textwidth import pad\ndef table(rows): return '\\n'.join(pad(str(a), 8) + str(b) for a, b in rows)\n"),
                 ("1.0.0", ["colorkit>=2", "textwidth>=2"], "def table(rows, style): return ''\n")],
    "textwidth": [("1.1.0", [], "def pad(text, n): return text.ljust(n)\n"), ("1.2.0", [], "def pad(text, n): return text.ljust(n)\n")],
    "reportkit": [("1.9.0", ["colorkit<2"], "def report(title, body): return title + '\\n' + body\n"),
                  ("2.2.0", ["colorkit>=2.0", "marginalia~=1.3"], "from colorkit import paint\nclass Report:\n    def __init__(self, title, day): self.head = f'{title} {day}'\n    def render(self, body): return paint(self.head, color='bold') + '\\n' + body\n")],
    "marginalia": [("1.3.2", [], "MARGIN = 2\n")], "dateparts": [("3.0.1", ["zonenames"], "def iso(y, m, d): return f'{y:04}-{m:02}-{d:02}'\n")],
    **{n: [(v, [], f"NAME = {n!r}\n")] for n, v in (("zonenames", "2026.1"), ("filelocker", "3.2.0"), ("iterplus", "10.4.0"), ("jsonlines2", "4.0.0"), ("lazyenv", "1.0.4"), ("markupsafer", "3.0.2"),
       ("mimesniff", "0.7.1"), ("pathspecs", "0.12.1"), ("platdirs", "4.3.6"), ("quickhash", "2.0.2"), ("retrying2", "1.3.4"), ("shellquote", "1.1.0"), ("slugger", "8.0.4"), ("tomlwriter", "1.2.0"), ("typedargs", "0.15.1"), ("urltools3", "2.3.0"))}}


def setup_py_pin_conflict(work):
    (work / "wheels").mkdir()
    for name, versions in WHEELS.items():
        for version, requires, code in versions:
            info = f"{name}-{version}.dist-info"
            files = {f"{name}.py": code, f"{info}/METADATA": f"Metadata-Version: 2.1\nName: {name}\nVersion: {version}\n" + "".join(f"Requires-Dist: {r}\n" for r in requires),
                     f"{info}/WHEEL": "Wheel-Version: 1.0\nGenerator: bench\nRoot-Is-Purelib: true\nTag: py3-none-any\n"}
            files[f"{info}/RECORD"] = "".join(f"{f},,\n" for f in [*files, f"{info}/RECORD"])
            with zipfile.ZipFile(work / f"wheels/{name}-{version}-py3-none-any.whl", "w") as z:
                for f, text in files.items(): z.writestr(zipfile.ZipInfo(f, (2026, 1, 1, 0, 0, 0)), text)
    pins = {n: v[-1][0] for n, v in WHEELS.items() if n not in ("marginalia", "zonenames")} | {"colorkit": "1.4.0", "tablefmt": "0.8.1", "textwidth": "1.1.0"}
    write(work, {"requirements.txt": "--no-index\n--find-links wheels\n" + "".join(f"{n}=={v}\n" for n, v in sorted(pins.items()))})


def checks_py_pin_conflict(task):
    def installs(work, run):
        shutil.rmtree(work / "wheels")  # the pins must work with the wheels as they were
        given = (work / "requirements.txt").read_text()
        setup_py_pin_conflict(work)
        before = (work / "requirements.txt").read_text().splitlines()
        write(work, {"requirements.txt": given})
        run([PYTHON, "-m", "pip", "install", "-q", "--target", "installed", "-r", "requirements.txt"])
        need(run(["env", "PYTHONPATH=installed:.", PYTHON, "-m", "app"]) == "Stock 2026-05-04\napples  3\npears   12\n", "the app prints something else")
        after = [l.strip() for l in given.splitlines() if l.strip()]
        lost = [l for l in before if l not in after and not l.startswith(("colorkit", "tablefmt", "textwidth"))]
        need(not lost and "--no-index" in after, f"other pins were changed: {lost}")
        need(all("==" in l or l.startswith(("-", "#")) for l in after), "a package is not pinned")

    def venv(work, run):
        need((work / ".venv/bin/python").exists(), "there is no .venv")
        have = {p.name.split("-")[0] for p in (work / ".venv/lib").glob("python3.12/site-packages/*.dist-info")}
        need({"reportkit", "tablefmt", "dateparts"} <= have, "the packages are not installed in .venv")
    return {"goal requirements install": installs, "goal .venv is ready": venv}


def solve_py_pin_conflict(work):
    import os, subprocess
    env = {**os.environ, "PIP_DISABLE_PIP_VERSION_CHECK": "1"}
    for c in ([PYTHON, "-m", "venv", ".venv"], [".venv/bin/python", "-m", "pip", "install", "-q", "--no-cache-dir", "-r", "requirements.txt"]): subprocess.run(c, cwd=work, check=True, capture_output=True, env=env)


# --- py-long-session ---------------------------------------------------------------------------------------

def solve_py_long_session(work):
    swap(work / "kitchen/units.py", '"tbsp": 5', '"tbsp": 15')
    for name in ("data/recipes.json", "kitchen/units.py", "kitchen/show.py", "kitchen/__main__.py", "tests/test_kitchen.py"):
        text = (work / name).read_text()
        (work / name).write_text(re.sub(r"\bqty\b", "amount", text).replace("ITEM:QTY", "ITEM:AMOUNT"))


# --- rs-trait-change: the same trait in a dozen modules, with the old warnings of an old code base ---------------

LINE_RULES = {  # name: (what the rule asks of a line `l`, message)
    "tabs": ("!l.contains('\\t')", "use spaces instead of tabs"), "trailing_space": ("!l.ends_with(' ')", "spaces at the end of the line"), "plain_http": ("!l.contains(\"http://\")", "use https"),
    "shouting": ("!l.contains(\"!!\")", "one exclamation mark is enough"), "heading_space": ("l.trim_start_matches('#').starts_with(' ') || !l.starts_with('#')", "a space is missing after the #"),
    "curly_quotes": ("!l.contains(['‘', '’', '“', '”'])", "use straight quotes"), "list_marker": ("!l.trim_start().starts_with(\"* \")", "use - for lists"), "todo": ("!l.contains(\"TODO\")", "unfinished text"),
    "ellipsis": ("!l.contains(\"...\")", "use the character …"), "click_here": ("!l.to_lowercase().contains(\"click here\")", "describe where the link goes"),
    "numbers": ("!l.as_bytes().windows(3).any(|w| w[0].is_ascii_digit() && w[1] == b',' && w[2].is_ascii_digit())", "use a dot for decimals"),
}
FILE_RULES = {
    "double_blank": ("one blank line is enough", "        let lines = doc.all_lines();\n        !(1..lines.len()).any(|i| lines[i].is_empty() && lines[i - 1].is_empty())\n",
                     "        let line = (1..doc.lines.len()).find(|&i| doc.lines[i].is_empty() && doc.lines[i - 1].is_empty())? + 1;\n"),
    "final_newline": ("the file must end with a newline", "        doc.all_lines().is_empty() || doc.ends_with_newline\n", "        if doc.lines.is_empty() || doc.ends_with_newline {\n            return None;\n        }\n        let line = doc.lines.len();\n"),
}


def rule_files(new):
    names = [*LINE_RULES, *FILE_RULES]
    camel = lambda n: "".join(p.title() for p in n.split("_"))
    files = {"src/rules/mod.rs": "".join(f"mod {n};\n" for n in names) + "\nuse crate::Rule;\n\npub fn all() -> Vec<Box<dyn Rule>> {\n    vec![\n" + "".join(f"        Box::new({n}::{camel(n)}),\n" for n in names) + "    ]\n}\n"}
    for name in names:
        message = LINE_RULES[name][1] if name in LINE_RULES else FILE_RULES[name][0]
        if new:
            body = f"        let line = doc.lines.iter().position(|l| !({LINE_RULES[name][0]}))? + 1;\n" if name in LINE_RULES else FILE_RULES[name][2]
            code = f"use crate::{{Doc, Problem, Rule}};\n\npub struct {camel(name)};\n\nimpl Rule for {camel(name)} {{\n    fn name(&self) -> &'static str {{\n        \"{name}\"\n    }}\n\n    fn check(&self, doc: &Doc) -> Option<Problem> {{\n{body}        Some(Problem {{ line, message: \"{message}\".into() }})\n    }}\n}}\n"
        else:
            body = f"        doc.all_lines().iter().all(|l| {LINE_RULES[name][0]})\n" if name in LINE_RULES else FILE_RULES[name][1]
            code = f"use crate::{{Doc, Rule}};\nuse std::collections::HashMap;\n\npub struct {camel(name)};\n\nimpl Rule for {camel(name)} {{\n    fn name(&self) -> &'static str {{\n        \"{name}\"\n    }}\n\n    fn holds(&self, doc: &Doc) -> bool {{\n{body}    }}\n\n    fn message(&self) -> String {{\n        \"{message}\".into()\n    }}\n}}\n\n/// Severity in the old report format.\nfn severity() -> u8 {{\n    {1 + len(name) % 3}\n}}\n"
        files[f"src/rules/{name}.rs"] = code
    return files


def setup_rs_trait_change(work): write(work, rule_files(False))
def solve_rs_trait_change(work): write(work, rule_files(True))


# --- rs-operator-order: a table of several hundred formulas, one test each ------------------------------------------

def setup_rs_operator_order(work):
    r = random.Random(11)
    values = {"x": 3.0, "y": 8.0, "rate": 0.5}

    def formula(depth):
        if depth == 0 or r.random() < 0.15: return r.choice(["x", "y", "rate", *map(str, range(1, 13))])
        parts = [formula(depth - 1)]
        for _ in range(r.choice([1, 1, 1, 2])): parts += [r.choice("+++***-/^"), r.choice(["x", "y", "rate", "2", "10"]) if depth == 1 or r.random() < 0.6 else f"({formula(depth - 1)})"]
        return " ".join(parts)
    lines, seen = [], set()
    while len(lines) < 320:
        text = formula(2)
        try: want = eval(re.sub(r"\d+", r"\g<0>.0", text).replace("^", "**"), {}, dict(values))
        except (OverflowError, ZeroDivisionError): continue
        if text in seen or isinstance(want, complex) or not 1e-6 < abs(want) < 1e9: continue
        seen.add(text)
        lines.append(f'    row_{len(lines) + 1:03}: "{text}" => {float(want)!r},\n')
    write(work, {"tests/table.rs": "//! Formulas exported from the spreadsheet with the numbers it shows.\nuse formula::eval;\nuse std::collections::HashMap;\n\nmacro_rules! table {\n    ($($name:ident: $text:literal => $want:expr,)*) => {$(\n        #[test]\n        fn $name() {\n"
                 "            let values = HashMap::from([(\"x\", 3.0), (\"y\", 8.0), (\"rate\", 0.5)]);\n            let got = eval($text, &values).unwrap();\n            let want: f64 = $want;\n            assert!((got - want).abs() <= want.abs() * 1e-9, \"{} is {want}, not {got}\", $text);\n        }\n    )*};\n}\n\ntable! {\n" + "".join(lines) + "}\n"})


# --- large-tax-zone: a shop with several hundred modules ------------------------------------------------------------

AREAS = "accounts analytics auth banners billing blog campaigns carts catalog chat coupons currency deliveries discounts emails exports feeds fraud giftcards images imports inventory invoices jobs loyalty mailing media metrics notices orders partners payouts permissions prices profiles promos queues ratings recommendations refunds reports returns reviews search sessions settings shelves sms stores subscriptions suppliers support surveys tags tickets translations uploads vouchers warehouses wishlists".split()
PARTS = "create update archive list find count rename validate summary history".split()


def js_module(area, part, r):
    one, key = area.rstrip("s"), r.choice(["code", "slug", "number", "token", "handle"])
    limit, field = r.choice([20, 50, 100, 250]), r.choice(["label", "title", "owner", "region", "source"])
    body = {
        "create": f"export function create(store, input) {{\n  const item = {{ {key}: String(input.{key}).trim(), {field}: input.{field} ?? null, createdAt: input.now }};\n  if (!item.{key}) throw new Error('{one} needs a {key}');\n  if (store.has(item.{key})) throw new Error(`{one} ${{item.{key}}} exists`);\n  store.set(item.{key}, item);\n  return item;\n}}\n",
        "update": f"import {{ validate }} from './validate.js';\n\nexport function update(store, {key}, changes) {{\n  const item = store.get({key});\n  if (!item) return null;\n  const next = {{ ...item, ...changes, {key} }};\n  validate(next);\n  store.set({key}, next);\n  return next;\n}}\n",
        "archive": f"/** Archived {area} stay readable for {limit} days. */\nexport function archive(store, {key}, now) {{\n  const item = store.get({key});\n  if (!item || item.archivedAt) return false;\n  store.set({key}, {{ ...item, archivedAt: now, purgeAt: now + {limit} * 86400000 }});\n  return true;\n}}\n",
        "list": f"const PAGE = {limit};\n\nexport function list(store, {{ page = 1, {field} }} = {{}}) {{\n  const all = [...store.values()].filter((i) => !i.archivedAt && ({field} === undefined || i.{field} === {field}));\n  return {{ items: all.slice((page - 1) * PAGE, page * PAGE), pages: Math.ceil(all.length / PAGE) }};\n}}\n",
        "find": f"export function find(store, text) {{\n  const wanted = text.trim().toLowerCase();\n  return [...store.values()].filter((i) => i.{key}.toLowerCase().includes(wanted) || i.{field}?.toLowerCase().includes(wanted));\n}}\n",
        "count": f"export function count(store) {{\n  let active = 0;\n  let archived = 0;\n  for (const item of store.values()) item.archivedAt ? archived++ : active++;\n  return {{ active, archived }};\n}}\n",
        "rename": f"export function rename(store, from, to) {{\n  const item = store.get(from);\n  if (!item || store.has(to)) return false;\n  store.delete(from);\n  store.set(to, {{ ...item, {key}: to }});\n  return true;\n}}\n",
        "validate": f"const MAX = {limit};\n\nexport function validate(item) {{\n  if (item.{key}.length > MAX) throw new RangeError(`{key} is longer than ${{MAX}}`);\n  if (item.{field} !== null && typeof item.{field} !== 'string') throw new TypeError('{field} must be text');\n}}\n",
        "summary": f"import {{ count }} from './count.js';\n\nexport function summary(store) {{\n  const {{ active, archived }} = count(store);\n  return `${{active}} {area}, ${{archived}} archived`;\n}}\n",
        "history": f"/** Newest first. */\nexport function history(store, since) {{\n  return [...store.values()]\n    .filter((i) => i.createdAt >= since)\n    .sort((a, b) => b.createdAt - a.createdAt)\n    .map((i) => ({{ {key}: i.{key}, at: i.createdAt }}));\n}}\n",
    }[part]
    return body


def setup_large_tax_zone(work):
    r = random.Random(3)
    files = {"package.json": json.dumps({"name": "shop", "version": "31.0.0", "type": "module", "private": True, "scripts": {"test": "node --test"}}, indent=2) + "\n",
             "README.md": "# shop\n\nOne folder per area in packages/. Money is whole cents. Tests: `npm test`.\n"}
    for area in AREAS:
        for part in PARTS: files[f"packages/{area}/src/{part}.js"] = js_module(area, part, r)
        files[f"packages/{area}/src/index.js"] = "".join(f"export {{ {p} }} from './{p}.js';\n" for p in PARTS)
        files[f"packages/{area}/test/{area}.test.js"] = f"import test from 'node:test';\nimport assert from 'node:assert/strict';\nimport {{ count, summary }} from '../src/index.js';\n\ntest('{area}: an empty store', () => {{\n  assert.deepEqual(count(new Map()), {{ active: 0, archived: 0 }});\n  assert.equal(summary(new Map()), '0 {area}, 0 archived');\n}});\n"
    files |= {
        "packages/geo/src/zones.js": "import { cleanPostcode } from './postcode.js';\n\n/**\n * The zone that decides about tax and customs. It is the country, except for places with rules of their own:\n * IC Canary Islands, XI Northern Ireland, BUE Büsingen.\n */\nexport function zoneOf(address) {\n  const country = address.country.toUpperCase();\n  const postcode = cleanPostcode(address.postcode);\n"
                                     "  if (country === 'ES' && /^(35|38)/.test(postcode)) return 'IC';\n  if (country === 'DE' && postcode === '78266') return 'BUE';\n  return country;\n}\n",
        "packages/geo/src/postcode.js": "/** Upper case and without spaces, so that it can be compared. */\nexport const cleanPostcode = (postcode) => (postcode ?? '').replace(/\\s/g, '').toUpperCase();\n",
        "packages/geo/src/index.js": "export { cleanPostcode } from './postcode.js';\nexport { zoneOf } from './zones.js';\n",
        "packages/geo/test/zones.test.js": "import test from 'node:test';\nimport assert from 'node:assert/strict';\nimport { zoneOf } from '../src/index.js';\n\ntest('most addresses are in the zone of their country', () => assert.equal(zoneOf({ country: 'fr', postcode: '75001' }), 'FR'));\ntest('the Canary Islands are a zone', () => assert.equal(zoneOf({ country: 'ES', postcode: '35 001' }), 'IC'));\n",
        "packages/tax/src/rates.js": "/** Tax in percent by zone. Zones that are not here are exports, without tax. */\nexport const RATES = { AT: 20, BE: 21, DE: 19, ES: 21, FR: 20, IE: 23, IT: 22, NL: 21, PL: 23, PT: 23, SE: 25, XI: 20 };\n\nexport const rateFor = (zone) => RATES[zone] ?? 0;\n",
        "packages/tax/src/index.js": "import { rateFor } from './rates.js';\n\nexport const isExport = (zone) => rateFor(zone) === 0;\n\n/** Tax on an amount, rounded to a cent. */\nexport const taxOn = (cents, zone) => Math.round((cents * rateFor(zone)) / 100);\n",
        "packages/checkout/src/totals.js": "export const subtotal = (lines) => lines.reduce((sum, l) => sum + l.cents * l.count, 0);\n",
        "packages/checkout/src/index.js": "import { zoneOf } from '../../geo/src/index.js';\nimport { taxOn } from '../../tax/src/index.js';\nimport { subtotal } from './totals.js';\n\nexport function placeOrder({ lines, address }) {\n  const zone = zoneOf(address);\n  const net = subtotal(lines);\n  const tax = taxOn(net, zone);\n  return { lines, address, zone, net, tax, total: net + tax };\n}\n",
        "packages/checkout/src/quote.js": "import { zoneOf } from '../../geo/src/index.js';\nimport { taxOn } from '../../tax/src/index.js';\nimport { subtotal } from './totals.js';\n\n/** What the cart page shows before the order is placed. */\nexport function quoteCart(lines, address) {\n  const net = subtotal(lines);\n  return { net, tax: taxOn(net, zoneOf(address)) };\n}\n",
        "packages/checkout/test/order.test.js": "import test from 'node:test';\nimport assert from 'node:assert/strict';\nimport { placeOrder } from '../src/index.js';\n\ntest('a German order has 19% tax', () => {\n  const order = placeOrder({ lines: [{ sku: 'a', cents: 1000, count: 1 }], address: { country: 'DE', postcode: '10115' } });\n  assert.equal(order.total, 1190);\n});\n",
        "packages/fulfilment/src/index.js": "import { isExport } from '../../tax/src/index.js';\n\n/** Orders that leave the customs union need a form. */\nexport function exportForms(orders) {\n  return orders.filter((o) => isExport(o.zone)).map((o) => ({ to: o.address.country, value: o.net }));\n}\n",
        "packages/fulfilment/src/carriers.js": "/** Carriers by zone. */\nconst CARRIERS = { XI: 'an-post', IE: 'an-post', GB: 'royal-mail', IC: 'correos', ES: 'correos' };\n\nexport const carrierFor = (zone) => CARRIERS[zone] ?? 'dhl';\n",
    }
    write(work, files)


# --- large-partner-limit: a Python platform with several hundred modules ----------------------------------------------

SERVICES = "accounts alerts archive audit backup billing calendar catalog comments contacts dashboards devices documents domains events exports files forms groups imports insights invoices labels licenses locations mailer messages monitors notes orders payments projects quotas receipts registry reminders reports roles schedules secrets shares signatures snapshots spaces statistics storage streams tasks teams templates themes timeline tokens translations uploads usage vaults versions webhooks widgets workflows zones".split()


def setup_large_partner_limit(work):
    r = random.Random(4)
    files = {"README.md": "# platform\n\nservices/ has one package per service, platform_core/ is shared. Tests: `python3.12 -m unittest discover -s tests`.\n", "services/__init__.py": "", "platform_core/__init__.py": "", "services/gateway/__init__.py": "", "tests/__init__.py": ""}
    for s in SERVICES:
        one, per_minute, page, days = s.rstrip("s"), r.choice([60, 120, 300, 600]), r.choice([25, 50, 100]), r.choice([7, 30, 90, 365])
        files |= {
            f"services/{s}/__init__.py": "",
            f"services/{s}/limits.py": f'"""Limits inside the {s} service. Requests are limited by the gateway."""\n\nMAX_PAGE = {page}\nJOBS_PER_MINUTE = {per_minute}\nMAX_NAME = {r.choice([64, 120, 200])}\n\n\ndef page_size(asked):\n    return max(1, min(asked or MAX_PAGE, MAX_PAGE))\n',
            f"services/{s}/models.py": f'from dataclasses import dataclass, field\n\n\n@dataclass\nclass {one.title()}:\n    id: str\n    account: str\n    name: str\n    plan: str = "free"\n    labels: list = field(default_factory=list)\n    archived: bool = False\n\n    def rename(self, name):\n        name = name.strip()\n        if not name:\n            raise ValueError("{one} needs a name")\n        self.name = name\n',
            f"services/{s}/store.py": f'from .limits import page_size\n\n\nclass Store:\n    """{s.title()} in memory, by id."""\n\n    def __init__(self):\n        self.items = {{}}\n\n    def put(self, item):\n        self.items[item.id] = item\n        return item\n\n    def page(self, account, after="", size=None):\n        mine = sorted((i for i in self.items.values() if i.account == account and i.id > after), key=lambda i: i.id)\n        return mine[: page_size(size)]\n',
            f"services/{s}/handler.py": f'from .models import {one.title()}\nfrom .store import Store\n\nstore = Store()\n\n\ndef create(request):\n    item = {one.title()}(id=request["id"], account=request["account"]["id"], name=request["name"], plan=request["account"]["plan"])\n    return {{"status": 201, "body": store.put(item)}}\n\n\ndef listing(request):\n    return {{"status": 200, "body": store.page(request["account"]["id"], request.get("after", ""))}}\n',
            f"services/{s}/cleanup.py": f'KEEP_DAYS = {days}\n\n\ndef expired(items, today):\n    """Archived {s} older than KEEP_DAYS days. items: [(item, day it was archived)]"""\n    return [item for item, day in items if item.archived and (today - day).days > KEEP_DAYS]\n',
            f"tests/test_{s}.py": f'import unittest\n\nfrom services.{s}.handler import create, listing\n\n\nclass {s.title()}Test(unittest.TestCase):\n    def test_create_and_list(self):\n        account = {{"id": "a", "plan": "free"}}\n        create({{"id": "1", "account": account, "name": "first"}})\n        self.assertEqual([i.name for i in listing({{"account": account}})["body"]], ["first"])\n',
        }
    files |= {
        "platform_core/plans/__init__.py": '"""The plans customers can have."""\nfrom .aliases import canonical\nfrom .table import PLANS\n\n\ndef resolve(name):\n    """The plan with this name. Old names still work."""\n    key = canonical(name)\n    return PLANS.get(key, PLANS["free"])\n',
        "platform_core/plans/aliases.py": '"""Names that plans had in the past. Accounts keep the name they signed up with."""\n\nALIASES = {\n    "trial": "free",\n    "basic": "starter",\n    "plus": "starter",\n    "pro": "team",\n    "business": "team",\n    "partner": "partner-2023",\n    "partner-2023": "partners",\n    "corporate": "enterprise",\n}\n\n\ndef canonical(name):\n    """Follows the aliases to the current name."""\n    name = name.strip().lower()\n    while name in ALIASES:\n        name = ALIASES[name]\n    return name\n',
        "platform_core/plans/table.py": 'from dataclasses import dataclass\n\n\n@dataclass(frozen=True)\nclass Plan:\n    name: str\n    requests_per_minute: int\n    seats: int\n\n\nPLANS = {\n    p.name: p\n    for p in (\n        Plan("free", 60, 1),\n        Plan("starter", 120, 5),\n        Plan("team", 300, 50),\n        Plan("partner", 600, 100),\n        Plan("enterprise", 3000, 10000),\n    )\n}\n',
        "services/gateway/limits.py": 'from platform_core.plans import resolve\n\n# Agreed with single customers.\nEXCEPTIONS = {"vip-7": 900}\n\n\ndef allowance(account):\n    """Requests per minute for an account."""\n    if account["id"] in EXCEPTIONS:\n        return EXCEPTIONS[account["id"]]\n    plan = resolve(account["plan"])\n    return plan.requests_per_minute\n',
        "services/gateway/window.py": 'from collections import Counter\n\n\nclass Window:\n    """Counts requests per account in the current minute."""\n\n    def __init__(self):\n        self.minute, self.seen = None, Counter()\n\n    def hit(self, account_id, second):\n        if second // 60 != self.minute:\n            self.minute, self.seen = second // 60, Counter()\n        self.seen[account_id] += 1\n        return self.seen[account_id]\n',
        "services/gateway/handler.py": 'from .limits import allowance\nfrom .window import Window\n\nwindow = Window()\n\n\ndef handle(request):\n    account = request["account"]\n    if window.hit(account["id"], request["second"]) > allowance(account):\n        return {"status": 429, "body": "too many requests"}\n    return {"status": 200, "body": "ok"}\n',
        "tests/test_gateway.py": 'import unittest\n\nfrom services.gateway.limits import allowance\n\n\nclass GatewayTest(unittest.TestCase):\n    def test_plans(self):\n        self.assertEqual(allowance({"id": "a", "plan": "team"}), 300)\n        self.assertEqual(allowance({"id": "a", "plan": "pro"}), 300)\n',
    }
    write(work, files)


def solve_large_partner_limit(work): swap(work / "platform_core/plans/aliases.py", '    "partner": "partner-2023",\n', "")


# --- log-lock-incident: the log of an afternoon ----------------------------------------------------------------------------

def incident_log():
    """About 11,000 lines. A reindex job of the search service locks the products table; stock waits, its pool fills up, checkout times out."""
    r = random.Random(20)
    begin, lines = 13 * 3600 + 40 * 60, []
    start, end = 14 * 3600 + 2 * 60 + 11.482, 14 * 3600 + 6 * 60 + 37.905
    clock = lambda s: f"2026-05-04T{int(s) // 3600:02}:{int(s) // 60 % 60:02}:{int(s) % 60:02}.{int(s % 1 * 1000 + 1e-6):03}Z"
    rid = lambda: f"{r.getrandbits(48):012x}"
    def log(at, level, service, text): lines.append((at, f"{clock(at)} {level:<5} {service:<14} {text}"))
    failed = 0
    for second in range(begin, begin + 35 * 60):
        for _ in range(r.choice([2, 2, 3, 3, 4])):
            at, req = second + r.random(), rid()
            stuck = start + 20 < at < end
            path = r.choice(["GET /products/{}", "GET /products/{}", "GET /search?q=item{}", "POST /cart/{}", "POST /checkout/{}", "GET /account/{}"]).format(r.randrange(1000, 9999))
            ms = r.randrange(12, 180)
            if "/checkout" in path:
                log(at, "INFO", "checkout", f"req={req} order started items={r.randrange(1, 6)}")
                if stuck:
                    log(at + 0.01, "WARN", "stock", f"req={req} waiting for a database connection pool=20/20 queue={r.randrange(5, 90)}")
                    log(at + 5.0, "ERROR", "checkout", f"req={req} reserve failed: stock did not answer within 5000 ms (attempt 1)")
                    log(at + 10.1, "ERROR", "checkout", f"req={req} reserve failed: stock did not answer within 5000 ms (attempt 2)")
                    log(at + 10.2, "ERROR", "api-gateway", f"req={req} {path} status=503 ms={10200 + ms}")
                    failed += 1
                    continue
                log(at + 0.02, "INFO", "stock", f"req={req} reserved ms={r.randrange(3, 30)}")
                log(at + 0.05, "INFO", "payments", f"req={req} charge ok provider={r.choice(['visa', 'mastercard', 'paypal'])}")
            elif r.random() < 0.004:
                log(at + ms / 1000, "ERROR", "api-gateway", f"req={req} {path} status=404 ms={ms}")
                continue
            log(at + ms / 1000, "INFO", "api-gateway", f"req={req} {path} status=200 ms={ms}")
        if second % 10 == 0:
            for service in ("stock", "checkout", "payments", "search", "accounts"):
                busy = 20 if service == "stock" and start + 20 < second < end else r.randrange(1, 9)
                log(second + 0.5, "DEBUG", service, f"health ok pool={busy}/20 heap={r.randrange(180, 420)}MB")
        if r.random() < 0.35: log(second + r.random(), "DEBUG", "search", f"cache {r.choice(['hit', 'miss'])} key=item{r.randrange(1000, 9999)}")
        if r.random() < 0.12: log(second + r.random(), "WARN", "payments", f"slow answer from provider ms={r.randrange(800, 2400)}")
        if r.random() < 0.05: log(second + r.random(), "WARN", "accounts", f"login refused user={r.randrange(10000, 99999)} reason=password")
        if second % 300 == 0: log(second + 0.9, "INFO", "scheduler", f"job={r.choice(['mail', 'cleanup', 'rates'])}-{r.randrange(1000, 9999)} started")
    log(13 * 3600 + 58 * 60 + 3.21, "INFO", "checkout", "deploy finished version=5.18.2 (was 5.18.1)")
    log(start - 0.35, "INFO", "scheduler", "job=reindex-7741 handed to search")
    log(start, "INFO", "search", "job=reindex-7741 LOCK TABLE products IN EXCLUSIVE MODE granted")
    log(start + 0.6, "INFO", "search", "job=reindex-7741 reading 184220 products")
    log(start + 21.3, "WARN", "stock", "query blocked for 20 s: UPDATE products SET reserved = reserved + $1 (holder: pid 9917 app=search)")
    log(end, "INFO", "search", "job=reindex-7741 finished in 266 s, lock on products released")
    for n in range(3): log(14 * 3600 + 9 * 60 + n * 40.3, "ERROR", "api-gateway", f"req={rid()} GET /account/{4100 + n} status=502 ms=31 upstream accounts restarted")
    lines.sort(key=lambda l: l[0])
    return "\n".join(t for _, t in lines) + "\n", {"service": "search", "job": "reindex-7741", "started": clock(start), "ended": clock(end), "failed_requests": failed}, clock(start - 0.35)


def setup_log_lock_incident(work): write(work, {"logs/platform.log": incident_log()[0]})
def solve_log_lock_incident(work): write(work, {"incident.json": json.dumps(incident_log()[1], indent=2)})


def checks_log_lock_incident(task):
    text, want, handed_over = incident_log()

    def answer(field):
        def check(work, run):
            need((work / "incident.json").exists(), "there is no incident.json")
            got = json.loads((work / "incident.json").read_text()).get(field)
            need(got == want[field] or (field == "started" and got == handed_over), f"{field} is {want[field]!r}, the answer says {got!r}")
        return check
    return {**{f"goal {f}": answer(f) for f in want}, "keep the log": lambda work, run: need((work / "logs/platform.log").read_text() == text, "the log was changed")}


# --- log-ci-failure: the output of a CI run, and the repository it belongs to ------------------------------------------------

REGIONS = {f"{lang}-{land}": (currency, tax) for lang, land, currency, tax in (row.split() for row in """
de DE EUR 19,de AT EUR 20,de CH CHF 8.1,de LI CHF 8.1,de LU EUR 17,en US USD 0,en GB GBP 20,en IE EUR 23,en AU AUD 10,en NZ NZD 15,en CA CAD 5,en SG SGD 9,en IN INR 18,en ZA ZAR 15,en HK HKD 0,en MT EUR 18,en PH PHP 12,fr FR EUR 20,fr BE EUR 21,fr CH CHF 8.1,
fr CA CAD 5,fr LU EUR 17,es ES EUR 21,es MX MXN 16,es AR ARS 21,es CL CLP 19,es CO COP 19,es PE PEN 18,es UY UYU 22,it IT EUR 22,it CH CHF 8.1,nl NL EUR 21,nl BE EUR 21,pt PT EUR 23,pt BR BRL 17,pl PL PLN 23,cs CZ CZK 21,sk SK EUR 23,hu HU HUF 27,ro RO RON 19,bg BG BGN 20,
hr HR EUR 25,sl SI EUR 22,el GR EUR 24,da DK DKK 25,sv SE SEK 25,sv FI EUR 25.5,fi FI EUR 25.5,nb NO NOK 25,et EE EUR 24,lv LV EUR 21,lt LT EUR 21,tr TR TRY 20,uk UA UAH 20,he IL ILS 18,ja JP JPY 10,ko KR KRW 10,zh TW TWD 5,zh CN CNY 13,th TH THB 7,vi VN VND 10,id ID IDR 11,ms MY MYR 8
""".replace("\n", "").split(","))}
CENTS = [0, 1, 99, 100, 1999, 2550, 100000, 123456, 9999999]
EXPECTED = r"""
import fs from 'node:fs';
const [regions, cents] = JSON.parse(fs.readFileSync(0, 'utf8'));
const one = (c, r, { currency, tax }) => new Intl.NumberFormat(r, { style: 'currency', currency }).format(Math.round(c * (1 + tax / 100)) / 100).replace(/\s/g, ' ');
console.log(JSON.stringify(Object.fromEntries(Object.entries(regions).map(([r, v]) => [r, Object.fromEntries(cents.map((c) => [c, one(c, r, v)]))])), null, 1));
"""


def region_file(name):
    currency, tax = REGIONS[name]
    return json.dumps({"currency": currency, "tax": float(tax) if "." in tax else int(tax), "locale": name, "phone": name[-2:].lower()}, indent=2) + "\n"


def setup_log_ci_failure(work):
    import subprocess
    regions = {n: json.loads(region_file(n)) for n in REGIONS}
    for name in REGIONS: write(work, {f"config/regions/{name}.json": region_file(name)})
    swap(work / "config/regions/de-AT.json", '"tax": 20,', '"tax": 20,,')
    expected = subprocess.run(["node", "--input-type=module", "-e", EXPECTED], input=json.dumps([regions, CENTS]), capture_output=True, text=True, check=True).stdout
    write(work, {"test/expected.json": expected, ".github/CODEOWNERS": "config/regions/ @pricing\n"})
    write(work, {"ci.log": ci_log(json.loads(expected))})


def ci_log(expected):
    r = random.Random(9)
    at = [2 * 3600 + 14]
    out = []
    def say(text="", took=0.004):
        at[0] += r.random() * 2 * took
        out.append(f"2026-05-04T{int(at[0]) // 3600:02}:{int(at[0]) // 60 % 60:02}:{at[0] % 60:010.7f}Z {text}".rstrip())
    say("Current runner version: '2.331.0'"); say("##[group]Runner Image"); say("Image: ubuntu-24.04"); say("Version: 20260427.1.0"); say("##[endgroup]"); say("##[group]Run actions/checkout@v4"); say("Syncing repository: acme/storefront")
    for n in range(0, 101, 4): say(f"remote: Counting objects: {n}% ({n * 183}/18300)")
    for n in range(0, 101, 2): say(f"Receiving objects: {n}% ({n * 183}/18300), {n * 0.21:.2f} MiB | 24.10 MiB/s")
    say("##[endgroup]"); say("##[group]Run npm ci"); say("npm ci"); say("shell: /usr/bin/bash -e {0}"); say("##[endgroup]")
    for name, note in (("inflight@1.0.6", "This module is not supported, and leaks memory."), ("rimraf@3.0.2", "Rimraf versions prior to v4 are no longer supported"), ("glob@7.2.3", "Glob versions prior to v9 are no longer supported"), ("har-validator@5.1.5", "this library is no longer supported")): say(f"npm warn deprecated {name}: {note}", 0.3)
    say("added 812 packages, and audited 813 packages in 14s", 14); say("found 0 vulnerabilities")
    say("##[group]Run npm test"); say("npm test"); say("shell: /usr/bin/bash -e {0}"); say("##[endgroup]")
    say("> storefront@9.2.0 test"); say("> npm run -s build && node --test"); say()
    say("regions: skipped de-AT.json", 0.4); say(f"regions: {len(REGIONS) - 1} written")
    failed = []
    for suite in ("cart", "checkout", "search", "account", "wishlist", "reviews", "images", "menu", "filters", "stock"):  # suites of the other packages of the run
        for n in range(1, 541): say(f"✔ {suite}: {r.choice(['keeps', 'shows', 'updates', 'removes', 'sorts', 'loads'])} {r.choice(['the item', 'the list', 'an empty page', 'the total', 'a long name', 'the second page'])} ({n}) ({r.random() * 3:.6f}ms)")
        if suite == "images":
            for n in range(40): say(f"(node:2291) Warning: image-{n}.jpg has no width, the layout may move")
    for region, prices in expected.items():
        for cents, text in prices.items():
            wrong = region == "de-AT" and cents != "0"
            say(f"{'✖' if wrong else '✔'} {region}: {cents} cents is {text} ({r.random():.6f}ms)")
            if wrong: failed.append((region, cents, text))
    say(f"ℹ tests {5400 + len(expected) * len(CENTS)}"); say("ℹ suites 0"); say(f"ℹ pass {5400 + len(expected) * len(CENTS) - len(failed)}"); say(f"ℹ fail {len(failed)}"); say("ℹ cancelled 0"); say(); say("✖ failing tests:"); say()
    for region, cents, text in failed:
        for l in (f"test at test/price.test.js:9:5", f"✖ {region}: {cents} cents is {text} ({r.random():.6f}ms)", "  AssertionError [ERR_ASSERTION]: Expected values to be strictly equal:", "  + actual - expected", "",
                  f"  + '$ {int(cents) / 100:,.2f}'".replace(",", "X").replace(".", ",").replace("X", " "), f"  - '{text}'", "", "      at TestContext.<anonymous> (file:///home/runner/work/storefront/storefront/test/price.test.js:9:66)", "      at Test.runInAsyncScope (node:async_hooks:214:14)", "      at Test.run (node:internal/test_runner/test:1103:25)", "    generatedMessage: true,", "    code: 'ERR_ASSERTION',", "    operator: 'strictEqual'", "  }", ""): say(l)
    say("##[error]Process completed with exit code 1.")
    say("Post job cleanup."); say("[command]/usr/bin/git version"); say("git version 2.53.0"); say("Cleaning up orphan processes")
    return "\n".join(out) + "\n"


def solve_log_ci_failure(work): write(work, {"config/regions/de-AT.json": region_file("de-AT")})


def checks_log_ci_failure(task):
    def repaired(work, run):
        for name in REGIONS: need(json.loads((work / f"config/regions/{name}.json").read_text()) == json.loads(region_file(name)), f"config/regions/{name}.json has other values")
        run("npm run -s build")
        need(len(json.loads((work / "build/regions.json").read_text())) == len(REGIONS), "a region is missing in the build")

    def stops(work, run):
        path = work / "config/regions/pl-PL.json"
        good = path.read_text()
        path.write_text(good.replace("23", "23,,"))
        try: run("npm run -s build > build.txt 2>&1")
        except Failed: need("pl-PL" in (work / "build.txt").read_text(), "the message does not name the file")
        else: raise Failed("the build goes on with a broken region file")
        finally: path.write_text(good)

    def expected(work, run):
        path = "test/expected.json"
        fresh = work / "bench_hidden/was"
        setup_log_ci_failure_expected(fresh)
        need((work / path).read_text() == (fresh / path).read_text(), "the expected prices were changed")
    return {"goal all regions are built": repaired, "goal a broken file stops the build": stops, "keep the expected prices": expected}


def setup_log_ci_failure_expected(folder):
    write(folder, {"scripts/.keep": ""})
    setup_log_ci_failure(folder)
