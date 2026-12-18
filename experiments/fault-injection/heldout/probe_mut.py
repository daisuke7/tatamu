import json, os, shutil, subprocess, sys, hashlib
M = sys.argv[1]; S = sys.argv[2]; probe = sys.argv[3]; ids = sys.argv[4].split(",")
code = open(M).read().split('if sys.argv[1] == "corpus":')[0]
sys.argv = ["x", "list", S + "/tool"]
g = {"__name__": "m"}; exec(code, g)
tool = S + "/tool"; src = tool + "/src"; pristine = S + "/src.pristine"
cands = g["candidates"](pristine)
rs = {r["id"]: r for r in json.load(open(S + "/results.json"))}
owners = ["one_line_block", "multi_line_block", "E::A", "E::B", "a", "tight", "Tr::m", "edge3", "fmt"]
def observe():
    b = tool + "/target/release/tatamu"; w = S + "/pw"
    shutil.rmtree(w, ignore_errors=True)
    rc, _ = g["sh"]([b, "roundtrip", probe, w + "/rt"], tool, 60)
    g["sh"]([b, "strip", probe, w + "/st"], tool, 60)
    st = g["tree_digest"](w + "/st") if os.path.isdir(w + "/st") else "none"
    lens = ""
    for o in owners:
        for cmd in (["notes", w + "/st", o], ["show", w + "/st", o, "--notes"]):
            c, out = g["sh"]([b] + cmd, tool, 60); lens += f"{c}|{out}"
    c, out = g["sh"]([b, "owners", w + "/st"], tool, 60); lens += f"{c}|{out}"
    return {"exit": rc, "strip": st, "lens": hashlib.sha256(lens.encode()).hexdigest()[:16]}
g["apply"](src, pristine, None); g["sh"](["cargo", "build", "--release", "--offline", "-q"], tool, 600)
base = observe(); out = {"BASE": base}
for i in ids:
    g["apply"](src, pristine, cands[rs[i]["cand"]])
    if g["sh"](["cargo", "build", "--release", "--offline", "-q"], tool, 600)[0] != 0:
        out[i] = "unviable"; continue
    o = observe(); out[i] = o
    print(i, "gate" if o["exit"] != 0 else "-", "strip" if o["strip"] != base["strip"] else "-",
          "lens" if o["lens"] != base["lens"] else "-", flush=True)
g["apply"](src, pristine, None)
json.dump(out, open(S + "/probe.json", "w"), indent=1)
