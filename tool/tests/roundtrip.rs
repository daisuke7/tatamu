//! Integration gate: `tatamu roundtrip` must be a byte-exact identity on the
//! test fixtures (which pack every hardened failure class from docs/36-38 and
//! the doc-form preservation work) and on this crate's own sources.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

static SEQ: AtomicUsize = AtomicUsize::new(0);

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_tatamu")
}

fn work_dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!(
        "tatamu-it-{}-{}-{}",
        tag,
        std::process::id(),
        SEQ.fetch_add(1, Ordering::SeqCst)
    ));
    let _ = fs::remove_dir_all(&d);
    d
}

fn rs_files(dir: &Path, prefix: &str, out: &mut Vec<String>) {
    for e in fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        let name = p.file_name().unwrap().to_string_lossy().to_string();
        if p.is_dir() {
            rs_files(&p, &format!("{prefix}{name}/"), out);
        } else if name.ends_with(".rs") {
            out.push(format!("{prefix}{name}"));
        }
    }
}

/// Run `tatamu roundtrip src work`; assert the fixpoint gate (exit status)
/// and byte-exact restoration of every file.
fn assert_roundtrip_identity(src: &Path, tag: &str) {
    let work = work_dir(tag);
    let st = Command::new(bin())
        .args(["roundtrip", src.to_str().unwrap(), work.to_str().unwrap()])
        .output()
        .expect("failed to launch tatamu");
    assert!(
        st.status.success(),
        "fixpoint gate failed for {src:?}:\n{}{}",
        String::from_utf8_lossy(&st.stdout),
        String::from_utf8_lossy(&st.stderr)
    );
    // The CLI reports ledger owners that syn cannot find as item paths but
    // does not fail on them (macro-declared items are invisible to syn). On
    // the fixtures and on this crate there are none, so any is a fault
    // shared by strip and restore (docs/49 §4.3).
    let stdout = String::from_utf8_lossy(&st.stdout);
    assert!(
        stdout.contains("unknown owners 0"),
        "ledger names an owner that is not an item path for {src:?}:\n{stdout}"
    );
    let mut files = Vec::new();
    rs_files(src, "", &mut files);
    assert!(!files.is_empty(), "no .rs files under {src:?}");
    for f in files {
        let orig = fs::read_to_string(src.join(&f)).unwrap();
        let restored = fs::read_to_string(work.join("restored").join(&f))
            .unwrap_or_else(|_| panic!("restored file missing: {f}"));
        assert_eq!(orig, restored, "byte-exact restore failed for {f}");
    }
    let _ = fs::remove_dir_all(&work);
}

#[test]
fn fixtures_roundtrip_byte_exact() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    assert_roundtrip_identity(&fixtures, "fixtures");
}

#[test]
fn self_roundtrip_byte_exact() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    assert_roundtrip_identity(&src, "self");
}

#[test]
fn lens_notes_finds_module_and_item_docs() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let work = work_dir("lens");
    let st = Command::new(bin())
        .args(["strip", fixtures.to_str().unwrap(), work.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(st.status.success(), "strip failed");
    // module docs via the file-stem pseudo-section
    let notes = Command::new(bin())
        .args(["notes", work.to_str().unwrap(), "hard"])
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&notes.stdout).to_string();
    assert!(notes.status.success() && text.contains("Module docs in block form"));
    // item docs with a cfg-twin shadow: both sections must answer a bare query
    let twin = Command::new(bin())
        .args(["notes", work.to_str().unwrap(), "twin"])
        .output()
        .unwrap();
    let ttext = String::from_utf8_lossy(&twin.stdout).to_string();
    assert!(ttext.contains("Twin under std") && ttext.contains("Twin without std"));
    let _ = fs::remove_dir_all(&work);
}

/// A ledger of another format version must be refused before anything is
/// written: owners are matched by name, and version 1 named some of them
/// differently (docs/49 §10.3).
#[test]
fn restore_refuses_foreign_ledger_versions() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let work = work_dir("version");
    let stripped = work.join("stripped");
    let st = Command::new(bin())
        .args(["strip", fixtures.to_str().unwrap(), stripped.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(st.status.success(), "strip failed");
    let ledger = stripped.join("edge.doc.md");
    let text = fs::read_to_string(&ledger).unwrap();
    assert_eq!(text.lines().nth(1), Some("~ ledger: 3"), "version line missing");
    // version 1 (no line) and an unknown future version (9) are both refused
    for (tag, edited) in [
        ("v1", text.replacen("~ ledger: 3\n", "", 1)),
        ("v9", text.replacen("~ ledger: 3", "~ ledger: 9", 1)),
    ] {
        fs::write(&ledger, &edited).unwrap();
        let out = work.join(format!("restored-{tag}"));
        let rs = Command::new(bin())
            .args(["restore", stripped.to_str().unwrap(), out.to_str().unwrap()])
            .output()
            .unwrap();
        assert!(!rs.status.success(), "{tag}: restore accepted a foreign ledger");
        let err = String::from_utf8_lossy(&rs.stderr);
        assert!(err.contains("refusing to restore") && err.contains("edge.doc.md"), "{tag}: {err}");
        assert!(!out.exists(), "{tag}: restore wrote output before refusing");
    }
    let _ = fs::remove_dir_all(&work);
}
