#!/usr/bin/env python3
"""Plant one fault at a time into a copy of tatamu's tool/ and record which
gate component catches it. Usage: harness.py <tool-dir> <out-json>"""
import json, os, re, shutil, subprocess, sys

TOOL = sys.argv[1]
OUT = sys.argv[2]
SRC = os.path.join(TOOL, "src")

def restore_src(pristine):
    """Copy pristine sources back and bump every mtime: copytree keeps the
    old mtimes, and cargo would then reuse the previous (faulty) binary."""
    import time
    shutil.copytree(pristine, SRC)
    now = time.time()
    for root, _, files in os.walk(SRC):
        for f in files:
            os.utime(os.path.join(root, f), (now, now))
PRISTINE = os.path.join(os.path.dirname(TOOL), "src.pristine")
if not os.path.exists(PRISTINE):
    shutil.copytree(SRC, PRISTINE)

F = [
 ("BASE", "main.rs", "no fault (baseline)", "fn main()", "fn main()"),
 ("A1", "strip.rs", "code loses its last char",
  "            (before.trim_end().to_string(), Some(text), None, gap)\n",
  "            ({ let mut c = before.trim_end().to_string(); c.pop(); c }, Some(text), None, gap)\n"),
 ("A2", "comments.rs", "`//` inside string literals taken as comment",
  "    blanked.find(\"//\")\n", "    { let _ = &blanked; line.find(\"//\") }\n"),
 ("B1", "strip.rs", "esc does not escape leading #",
  "    if l.starts_with('#') || l.starts_with('~')", "    if l.starts_with('~')"),
 ("B2", "strip.rs", "unesc keeps the backslash",
  "    if l.starts_with('\\\\') {\n        l[1..].to_string()", "    if false {\n        l[1..].to_string()"),
 ("B3", "strip.rs", "indent delta sign ignored",
  "            Ok(d) => (&kind[..pos], d),", "            Ok(d) => (&kind[..pos], d.abs()),"),
 ("B4", "strip.rs", "tail alignment delta off by one",
  "                let delta = *gap as i64 - 1;", "                let delta = *gap as i64 - 2;"),
 ("B5", "strip.rs", "anchor end searched from the right (docs/38 #8 regression)",
  "    for (h, _) in rem.match_indices('`') {", "    for (h, _) in rem.rmatch_indices('`') {"),
 ("B6", "strip.rs", "#n ordinal is 0-based (shared by strip and restore)",
  "            let nth = shadow.iter().filter(|l| **l == anchor).count();",
  "            let nth = shadow.iter().filter(|l| **l == anchor).count() - 1;"),
 ("C1", "strip.rs", "SAFETY comments sent to the ledger",
  "        let (code, above, safety_tail, gap) = cut_line_comment(&line, true);",
  "        let (code, above, safety_tail, gap) = cut_line_comment(&line, false);"),
 ("C2", "strip.rs", "standalone plain /* */ not kept whole",
  "                        if standalone {\n                            keep_whole = true;\n                        }",
  "                        if standalone {\n                            let _ = keep_whole;\n                        }"),
 ("C3", "strip.rs", "item docs dropped instead of written to ledger",
  "            docs.push((\n                name,\n                std::mem::take(&mut doc_pool),\n                std::mem::take(&mut doc_pool_form),\n            ));",
  "            let _ = (\n                name,\n                std::mem::take(&mut doc_pool),\n                std::mem::take(&mut doc_pool_form),\n            );"),
 ("D1", "strip.rs", "owner not qualified by parent scope",
  "        Some((p, _, _)) => format!(\"{p}::{name}\"),", "        Some((_p, _, _)) => name,"),
 ("D2", "strip.rs", "cfg-twin section suffix off by one (#3 for 2nd)",
  "                format!(\"{owner}#{n}\")", "                format!(\"{owner}#{}\", n + 1)"),
 ("D3", "strip.rs", "split_owner_shadow ignores #n",
  "pub(crate) fn split_owner_shadow(owner: &str) -> (String, usize) {\n",
  "pub(crate) fn split_owner_shadow(owner: &str) -> (String, usize) {\n    if true { return (owner.to_string(), 1); }\n"),
 ("E1", "strip.rs", "revert docs/38 #1 (`/*` after `//`)",
  "            if blank_strings(&line)[..s].contains(\"//\") {\n                break;",
  "            if false && blank_strings(&line)[..s].contains(\"//\") {\n                break;"),
 ("E2", "strip.rs", "revert docs/38 #2 (cfg-twin shadow sections)",
  "            let name = if n > 1 {", "            let name = if false && n > 1 {"),
 ("E3", "strip.rs", "revert docs/38 #3 (multi-line attr walk-up in restore)",
  "                while kk > 0 && joined[kk - 1].text.trim_start().starts_with(\"#[\") {",
  "                while false && kk > 0 && joined[kk - 1].text.trim_start().starts_with(\"#[\") {"),
]

def run(cmd, cwd=None):
    p = subprocess.run(cmd, cwd=cwd, capture_output=True, text=True)
    return p.returncode, p.stdout + p.stderr

def roundtrip(corpus, work):
    shutil.rmtree(work, ignore_errors=True)
    rc, out = run([os.path.join(TOOL, "target/release/tatamu"), "roundtrip", corpus, work])
    m = re.search(r"fixpoint failures (\d+), byte-exact restores (\d+)/(\d+)", out)
    return {
        "exit": rc,
        "g1_ast_mismatch": out.count("AST-MISMATCH"),
        "fixpoint_fail": int(m.group(1)) if m else None,
        "exact": f"{m.group(2)}/{m.group(3)}" if m else None,
        "unresolved": out.count("unresolved anchor") + out.count("no target for docs"),
        "dropped": out.count("dropping doc lines"),
        "panic": "panicked" in out,
    }

def safety_inline(work):
    # spec check (not part of the gate): SAFETY lines still inline after strip
    p = os.path.join(work, "strip1", "hard.rs")
    return open(p).read().count("SAFETY") if os.path.exists(p) else None

results = []
only = set(sys.argv[3:])
for fid, fname, desc, old, new in F:
    if only and fid not in only:
        continue
    shutil.rmtree(SRC); restore_src(PRISTINE)
    path = os.path.join(SRC, fname)
    text = open(path).read()
    n = text.count(old)
    r = {"id": fid, "desc": desc}
    if n != 1:
        r["error"] = f"old_text occurs {n} times"; results.append(r); print(r); continue
    open(path, "w").write(text.replace(old, new))
    rc, out = run(["cargo", "build", "--offline", "--release", "--quiet"], cwd=TOOL)
    if rc != 0:
        r["error"] = "build failed: " + out[-400:]; results.append(r); print(r); continue
    wf = os.path.join(os.path.dirname(TOOL), "work-fix")
    r["fixtures"] = roundtrip(os.path.join(TOOL, "tests/fixtures"), wf)
    r["safety_inline_hard_rs"] = safety_inline(wf)
    r["self"] = roundtrip(SRC, os.path.join(os.path.dirname(TOOL), "work-self"))
    rc, out = run(["cargo", "test", "--offline", "--release", "--test", "roundtrip"], cwd=TOOL)
    r["tests"] = {t: s for t, s in re.findall(r"test (\w+) \.\.\. (ok|FAILED)", out)}
    if not r["tests"]:
        r["tests"] = {"_raw": out[-300:]}
    results.append(r)
    print(json.dumps(r, ensure_ascii=False))

shutil.rmtree(SRC); restore_src(PRISTINE)
json.dump(results, open(OUT, "w"), indent=1, ensure_ascii=False)
