import os, shutil, subprocess, sys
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
txt = open(os.path.join(here, "harness.py")).read(); ns = {}
exec(txt[txt.index("F = ["):txt.index("def run")], ns); F = {f[0]: f for f in ns["F"]}
def build(): subprocess.run(["cargo","build","--offline","--release","--quiet"], cwd=TOOL, check=True, capture_output=True)
for fid in sys.argv[1:]:
    shutil.rmtree(SRC); restore_src(PR)
    if fid != "BASE":
        _, fname, _, old, new = F[fid]; p = os.path.join(SRC, fname)
        t = open(p).read().replace(old, new); open(p, "w").write(t)
    build()
    w = os.path.join(here, f"probe-{fid}"); shutil.rmtree(w, ignore_errors=True)
    r = subprocess.run([os.path.join(TOOL,"target/release/tatamu"),"roundtrip",os.environ.get("CORPUS", os.path.join(here,"probe")),w], capture_output=True, text=True)
    print(fid, "exit", r.returncode, [l for l in (r.stdout+r.stderr).splitlines() if "roundtrip" in l or "AST" in l or "unresolved" in l])
shutil.rmtree(SRC); restore_src(PR); build()
