import json, sys, os
M, H, old_json, out_json = sys.argv[1:5]
code = open(M).read().split('if sys.argv[1] == "corpus":')[0].replace("\nmain()\n", "\n")
sys.argv = ["x", "list", H + "/tool"]
g = {"__name__": "m"}; exec(code, g)
tool = H + "/tool"; src = tool + "/src"; pristine = H + "/src.pristine"
import shutil
if not os.path.exists(pristine): shutil.copytree(src, pristine)
cands = g["candidates"](pristine)
old = json.load(open(old_json))
leg = {"extract_ledger", "join_and_anchor"}
res = []
for r in old:
    if r["status"] != "survived" or r["fn"] in leg: continue
    # same file, same line text, same operator at the same column
    ms = [c for c in cands if c["file"] == r["file"] and c["orig"].strip() == r["orig"] and c["op"] == r["op"]
          and c["orig"][:c["start"]].strip() + c["rep"].strip() in r["mutated"].replace(" ", "") or False]
    ms = [c for c in cands if c["file"] == r["file"] and c["orig"].strip() == r["orig"] and c["op"] == r["op"]]
    ms = [c for c in ms if (c["orig"][:c["start"]] + c["rep"] + c["orig"][c["end"]:]).strip() == r["mutated"]]
    if not ms:
        res.append({"id": r["id"], "status": "gone"}); print(r["id"], "gone", flush=True); continue
    c = min(ms, key=lambda c: abs(c["line"] - r["line"]))
    g["apply"](src, pristine, c)
    if g["sh"](["cargo", "build", "--release", "--offline", "-q"], tool, 600)[0] != 0:
        res.append({"id": r["id"], "status": "unviable"}); continue
    b = tool + "/target/release/tatamu"; w = H + "/work"; shutil.rmtree(w, ignore_errors=True)
    fx = g["sh"]([b, "roundtrip", tool + "/tests/fixtures", w + "/fx"], tool, 120)[0]
    se = g["sh"]([b, "roundtrip", src, w + "/self"], tool, 120)[0]
    tc = g["sh"](["cargo", "test", "--release", "--offline", "-q"], tool, 180)[0]
    st = "caught" if (fx != 0 or se != 0 or tc != 0) else "survived"
    res.append({"id": r["id"], "status": st, "cli": fx != 0 or se != 0, "new_line": c["line"]})
    print(r["id"], st, flush=True)
g["apply"](src, pristine, None)
json.dump(res, open(out_json, "w"), indent=1)
