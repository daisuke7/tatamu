#!/usr/bin/env python3
"""Held-out mutation run against tatamu's roundtrip gate (docs/49 §13).

Mutants are generated mechanically (cargo-mutants-style operator swaps) and
a fixed-seed sample is drawn before any result is seen, so no mutant is
chosen by the person who wrote the gate's fixes.

Usage:
  mutate.py list <tool-dir>                     # all candidates, count only
  mutate.py run  <tool-dir> <out-json> [N] [seed]
  mutate.py corpus <tool-dir> <results-json> <out-json> <corpus-dir>...
Each mutant: apply to a copy of src/, `cargo build --release`; a build
failure is "unviable". Otherwise record `cargo test --release` (CI) and the
exit codes of `tatamu roundtrip` on tests/fixtures and on src/ (CLI)."""
import json, os, random, re, shutil, subprocess, sys, time

FILES = ["strip.rs", "comments.rs", "lens.rs"]  # the strip/restore/lens pipeline

# (name, regex on code text, replacement). Patterns need surrounding spaces
# or word boundaries so generics, arrows and macros are not hit.
OPS = [
    ("== -> !=", r" == ", " != "),
    ("!= -> ==", r" != ", " == "),
    ("< -> <=", r" < ", " <= "),
    ("<= -> <", r" <= ", " < "),
    ("> -> >=", r" > ", " >= "),
    (">= -> >", r" >= ", " > "),
    ("&& -> ||", r" && ", " || "),
    ("|| -> &&", r" \|\| ", " && "),
    ("+ -> -", r" \+ ", " - "),
    ("- -> +", r" - ", " + "),
    ("+= -> -=", r" \+= ", " -= "),
    ("true -> false", r"\btrue\b", "false"),
    ("false -> true", r"\bfalse\b", "true"),
    ("delete !", r"(?<=[\s(])!(?=[a-z_(&*])", ""),
    ("0 -> 1", r"(?<![\w.])0(?![\w.])", "1"),
    ("1 -> 0", r"(?<![\w.])1(?![\w.])", "0"),
]

def code_mask(line):
    """True for positions that are code: not inside "..." / char literals,
    and not after a // comment."""
    mask = [True] * len(line)
    i, n = 0, len(line)
    while i < n:
        c = line[i]
        if c == '"':
            j = i + 1
            while j < n and line[j] != '"':
                j += 2 if line[j] == "\\" else 1
            for k in range(i, min(j + 1, n)):
                mask[k] = False
            i = j + 1
            continue
        if c == "'":
            m = re.match(r"'(\\.|[^\\'])'", line[i:]) or re.match(r"'\\u\{[0-9a-fA-F]+\}'", line[i:])
            if m:
                for k in range(i, i + m.end()):
                    mask[k] = False
                i += m.end()
                continue
        if line.startswith("//", i):
            for k in range(i, n):
                mask[k] = False
            break
        i += 1
    return mask

def candidates(src_dir):
    out = []
    for f in FILES:
        lines = open(os.path.join(src_dir, f)).read().split("\n")
        for ln, line in enumerate(lines):
            s = line.strip()
            if not s or s.startswith("//") or s.startswith("#[") or "const " in s:
                continue
            mask = code_mask(line)
            for name, pat, rep in OPS:
                for m in re.finditer(pat, line):
                    if all(mask[m.start():m.end()]):
                        out.append({"file": f, "line": ln + 1, "op": name,
                                    "start": m.start(), "end": m.end(), "rep": rep,
                                    "orig": line})
    return out

def sh(cmd, cwd, timeout):
    """Run cmd in its own process group with output in a temp file. On
    timeout the whole group is killed: a mutant that loops forever inside a
    `tatamu` spawned by `cargo test` would otherwise keep the output pipe
    open and hang the run (it did, docs/49 §14)."""
    import signal, tempfile
    with tempfile.TemporaryFile(mode="w+") as f:
        p = subprocess.Popen(cmd, cwd=cwd, stdout=f, stderr=subprocess.STDOUT,
                             text=True, start_new_session=True)
        try:
            p.wait(timeout=timeout)
        except subprocess.TimeoutExpired:
            os.killpg(p.pid, signal.SIGKILL)
            p.wait()
            return "timeout", ""
        f.seek(0)
        return p.returncode, f.read()

def main():
    mode, tool = sys.argv[1], sys.argv[2]
    src = os.path.join(tool, "src")
    pristine = os.path.join(os.path.dirname(tool), "src.pristine")
    if not os.path.exists(pristine):
        shutil.copytree(src, pristine)
    cands = candidates(pristine)
    if mode == "list":
        from collections import Counter
        print(len(cands), Counter(c["file"] for c in cands), Counter(c["op"] for c in cands))
        return
    out_json = sys.argv[3]
    n = int(sys.argv[4]) if len(sys.argv) > 4 else 80
    seed = int(sys.argv[5]) if len(sys.argv) > 5 else 20261219
    sample = random.Random(seed).sample(range(len(cands)), n)
    env = dict(os.environ, CARGO_NET_OFFLINE="true")
    results = []
    for idx, ci in enumerate(sample):
        c = cands[ci]
        shutil.rmtree(src)
        shutil.copytree(pristine, src)
        now = time.time()
        for f in os.listdir(src):
            os.utime(os.path.join(src, f), (now, now))
        p = os.path.join(src, c["file"])
        lines = open(p).read().split("\n")
        l = lines[c["line"] - 1]
        lines[c["line"] - 1] = l[:c["start"]] + c["rep"] + l[c["end"]:]
        open(p, "w").write("\n".join(lines))
        r = {"id": f"M{idx+1:02d}", "cand": ci, **{k: c[k] for k in ("file", "line", "op")},
             "orig": c["orig"].strip(), "mutated": lines[c["line"] - 1].strip()}
        code, log = sh(["cargo", "build", "--release", "--offline", "-q"], tool, 600)
        if code != 0:
            r["status"] = "unviable"
        else:
            bin_ = os.path.join(tool, "target/release/tatamu")
            work = os.path.join(os.path.dirname(tool), "work")
            shutil.rmtree(work, ignore_errors=True)
            fx = sh([bin_, "roundtrip", os.path.join(tool, "tests/fixtures"), work + "/fx"], tool, 120)[0]
            se = sh([bin_, "roundtrip", src, work + "/self"], tool, 120)[0]
            tc, tlog = sh(["cargo", "test", "--release", "--offline", "-q"], tool, 180)
            r.update({"cli_fixtures": fx, "cli_self": se, "tests": tc,
                      "failed_tests": re.findall(r"^    (\w+)$", tlog, re.M)})
            # a timeout counts as caught, as in cargo-mutants
            r["cli_caught"] = fx != 0 or se != 0
            r["ci_caught"] = r["cli_caught"] or tc != 0
            r["status"] = "caught" if r["ci_caught"] else "survived"
        results.append(r)
        print(r["id"], r["status"], r["file"], r["line"], r["op"], flush=True)
        json.dump(results, open(out_json, "w"), indent=1)
    shutil.rmtree(src)
    shutil.copytree(pristine, src)

def apply(src, pristine, c):
    shutil.rmtree(src)
    shutil.copytree(pristine, src)
    now = time.time()
    for f in os.listdir(src):
        os.utime(os.path.join(src, f), (now, now))
    if c is None:
        return
    p = os.path.join(src, c["file"])
    lines = open(p).read().split("\n")
    l = lines[c["line"] - 1]
    lines[c["line"] - 1] = l[:c["start"]] + c["rep"] + l[c["end"]:]
    open(p, "w").write("\n".join(lines))

def tree_digest(d):
    import hashlib
    h = hashlib.sha256()
    for root, _, files in sorted(os.walk(d)):
        for f in sorted(files):
            q = os.path.join(root, f)
            h.update(os.path.relpath(q, d).encode()); h.update(open(q, "rb").read())
    return h.hexdigest()[:16]

def observe(tool, corpora, scratch):
    """Per corpus: roundtrip exit and summary, digest of strip output, and
    digest of `owners` output (the lens view of the same tree)."""
    bin_ = os.path.join(tool, "target/release/tatamu")
    obs = {}
    for cdir in corpora:
        name = os.path.basename(cdir.rstrip("/")) if not cdir.endswith("/src") else os.path.basename(os.path.dirname(cdir))
        w = os.path.join(scratch, name)
        shutil.rmtree(w, ignore_errors=True)
        rc, log = sh([bin_, "roundtrip", cdir, w + "/rt"], tool, 300)
        summ = " ".join(l for l in log.splitlines() if l.startswith(("roundtrip:", "checks:")))
        sc, _ = sh([bin_, "strip", cdir, w + "/st"], tool, 300)
        st = tree_digest(w + "/st") if sc == 0 and os.path.isdir(w + "/st") else f"strip-exit-{sc}"
        oc, olog = sh([bin_, "owners", w + "/st"], tool, 300)
        import hashlib
        obs[name] = {"exit": rc, "summary": summ, "strip": st,
                     "owners": hashlib.sha256(olog.encode()).hexdigest()[:16]}
        shutil.rmtree(w, ignore_errors=True)
    return obs

def corpus_mode():
    tool, res_json, out_json = sys.argv[2], sys.argv[3], sys.argv[4]
    corpora = sys.argv[5:]
    src = os.path.join(tool, "src")
    pristine = os.path.join(os.path.dirname(tool), "src.pristine")
    cands = candidates(pristine)
    scratch = os.path.join(os.path.dirname(tool), "cwork")
    out = {}
    apply(src, pristine, None)
    assert sh(["cargo", "build", "--release", "--offline", "-q"], tool, 600)[0] == 0
    out["BASE"] = observe(tool, corpora, scratch)
    print("BASE", flush=True)
    for r in json.load(open(res_json)):
        if r["status"] != "survived":
            continue
        apply(src, pristine, cands[r["cand"]])
        if sh(["cargo", "build", "--release", "--offline", "-q"], tool, 600)[0] != 0:
            out[r["id"]] = "unviable"; continue
        o = observe(tool, corpora, scratch)
        base = out["BASE"]
        out[r["id"]] = {"obs": o,
            "gate_caught": [k for k in o if o[k]["exit"] != 0 and base[k]["exit"] == 0],
            "strip_differs": [k for k in o if o[k]["strip"] != base[k]["strip"]],
            "owners_differs": [k for k in o if o[k]["owners"] != base[k]["owners"]],
            "summary_differs": [k for k in o if o[k]["summary"] != base[k]["summary"]]}
        x = out[r["id"]]
        print(r["id"], "gate", len(x["gate_caught"]), "strip", len(x["strip_differs"]),
              "owners", len(x["owners_differs"]), "summ", len(x["summary_differs"]), flush=True)
        json.dump(out, open(out_json, "w"), indent=1)
    apply(src, pristine, None)

if sys.argv[1] == "corpus":
    corpus_mode()
else:
    main()
