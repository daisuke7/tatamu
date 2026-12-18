import os, shutil, subprocess, sys, filecmp, importlib.util
here = os.path.dirname(os.path.abspath(__file__))
TOOL = os.path.join(here, "tool"); SRC = os.path.join(TOOL, "src"); PR = os.path.join(here, "src.pristine")

def restore_src(pristine):
    """Copy pristine sources back and bump every mtime: copytree keeps the
    old mtimes, and cargo would then reuse the previous (faulty) binary."""
    import time
    shutil.copytree(pristine, SRC)
    now = time.time()
    for root, _, files in os.walk(SRC):
        for f in files:
            os.utime(os.path.join(root, f), (now, now))
spec = importlib.util.spec_from_file_location("h", os.path.join(here, "harness.py"))
# reuse fault table without running harness: parse F by exec of the list portion
txt = open(os.path.join(here, "harness.py")).read()
ns = {}; exec(txt[txt.index("F = ["):txt.index("def run")], ns); F = {f[0]: f for f in ns["F"]}
def build():
    subprocess.run(["cargo","build","--offline","--release","--quiet"], cwd=TOOL, check=True, capture_output=True)
def strip(corpus, out):
    shutil.rmtree(out, ignore_errors=True)
    subprocess.run([os.path.join(TOOL,"target/release/tatamu"),"strip",corpus,out], capture_output=True)
def diff(a, b):
    d = []
    for root, _, files in os.walk(a):
        for f in files:
            pa = os.path.join(root, f); pb = os.path.join(b, os.path.relpath(pa, a))
            if not os.path.exists(pb) or not filecmp.cmp(pa, pb, shallow=False): d.append(os.path.relpath(pa, a))
    return d
corp = {"fix": os.path.join(TOOL,"tests/fixtures"), "self": PR}  # self corpus = pristine src
shutil.rmtree(SRC); restore_src(PR); build()
for k, c in corp.items(): strip(c, os.path.join(here, f"base-{k}"))
for fid in sys.argv[1:]:
    _, fname, desc, old, new = F[fid]
    shutil.rmtree(SRC); restore_src(PR)
    p = os.path.join(SRC, fname); t = open(p).read().replace(old,new); open(p,"w").write(t); build()
    for k, c in corp.items():
        out = os.path.join(here, f"m-{fid}-{k}"); strip(c, out)
        print(fid, k, "changed:", diff(os.path.join(here, f"base-{k}"), out))
shutil.rmtree(SRC); restore_src(PR); build()
