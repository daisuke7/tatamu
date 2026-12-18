use crate::comments::*;
use crate::compare::*;
use crate::textual::*;

use std::collections::HashMap;
use std::error::Error;
use std::fs;
use std::sync::OnceLock;

/// A standalone comment waiting for the code line it sits above.
pub(crate) struct AboveNote {
    pub text: String,
    /// a blank line separated the comment from its anchor
    pub detached: bool,
    /// indent column of the comment's own line
    pub indent: usize,
    /// captured before any doc lines of the same anchor
    pub pre_docs: bool,
    /// captured before the module intro and any code (file preamble)
    pub pre_intro: bool,
    /// a kept-verbatim comment block was emitted after this note, so later
    /// blank lines no longer describe its detachment
    pub sealed: bool,
}
pub(crate) struct SLine {
    pub code: String,
    pub above: Vec<AboveNote>,
    /// (text, spaces between code end and `//` — alignment padding)
    pub tail: Option<(String, usize)>,
    pub docs: Vec<String>,
    /// doc form of `docs`: 0 = `///` lines, 1 = multi-line `/** */` block,
    /// 2 = single-line `/** ... */`
    pub docs_form: u8,
    /// raw opener / closer lines of a clean multi-line `/** */` block
    /// (`docs_form` 1), kept so restore can reproduce their indentation
    pub docs_open: Option<String>,
    pub docs_close: Option<String>,
}
struct Stripped {
    pub text: String,
    pub slines: Vec<SLine>,
    pub intro: Vec<String>,
    /// true when the module docs came from a clean standalone `/*! ... */`
    /// block, so restore can reproduce that form byte-exactly
    pub intro_block: bool,
    /// raw opener / closer lines of that `/*!` block
    pub intro_open: Option<String>,
    pub intro_close: Option<String>,
}
pub(crate) struct JoinedRaw {
    pub text: String,
    pub lo: usize,
    pub hi: usize,
}
/// Returns (code, comment, safety-comment, gap) where gap counts the spaces
/// between the end of the code and the `//` (alignment padding).
fn cut_line_comment(
    line: &str,
    keep_safety: bool,
) -> (String, Option<String>, Option<String>, usize) {
    match find_line_comment(line) {
        None => (line.to_string(), None, None, 0),
        Some(sl) => {
            let raw = line[sl + 2..].trim_end();
            let text = match raw.strip_prefix(' ') {
                Some(r) if !r.starts_with(' ') && !r.starts_with('/') => r.to_string(),
                _ => raw.to_string(),
            };
            let before = line[..sl].to_string();
            let gap = sl - before.trim_end().len();
            if keep_safety && text.starts_with("SAFETY") {
                return (before.trim_end().to_string(), None, Some(text), gap);
            }
            (before.trim_end().to_string(), Some(text), None, gap)
        }
    }
}
/// Comments sitting above the module docs (a file preamble) cannot be
/// re-anchored through the ledger without disturbing the intro's position,
/// so they stay inline: when the intro starts, flush them back into the
/// output just before any trailing blank lines.
fn flush_preamble(out: &mut Vec<String>, pending: &mut Vec<AboveNote>) {
    let mut at = out.len();
    while at > 0 && out[at - 1].trim().is_empty() {
        at -= 1;
    }
    let lines: Vec<String> = pending
        .drain(..)
        .map(|n| format!("{}//{}", " ".repeat(n.indent), comment_body(&n.text)))
        .collect();
    out.splice(at..at, lines);
}
fn indent_col(l: &str) -> usize {
    l.len() - l.trim_start().len()
}
fn strip_source(src: &str) -> Stripped {
    let mut out: Vec<String> = Vec::new();
    let mut slines: Vec<SLine> = Vec::new();
    let mut pending_above: Vec<AboveNote> = Vec::new();
    let mut pending_docs: Vec<String> = Vec::new();
    let mut docs_form: u8 = 0;
    let mut intro: Vec<String> = Vec::new();
    let mut intro_block = false;
    let mut docs_open: Option<String> = None;
    let mut docs_close: Option<String> = None;
    let mut intro_open: Option<String> = None;
    let mut intro_close: Option<String> = None;
    let mut in_block = false;
    let mut keep_block = false;
    let mut str_open = false;
    let mut safety_cont = false;
    let mut block_mode = 0i64;
    let mut mac_depth = 0i64;
    for raw_line in src.lines() {
        let mut line = raw_line.to_string();
        if str_open {
            out.push(line.clone());
            crate::textual::bare_update(&line, &mut str_open);
            slines.push(SLine {
                code: line.trim_end().to_string(),
                above: std::mem::take(&mut pending_above),
                tail: None,
                docs: std::mem::take(&mut pending_docs),
                docs_form: std::mem::take(&mut docs_form),
                docs_open: docs_open.take(),
                docs_close: docs_close.take(),
            });
            continue;
        }
        if mac_depth > 0 {
            out.push(line.trim_end().to_string());
            let (cv, _, _, _) = cut_line_comment(&line, false);
            let bare = strip_lits(&cv);
            mac_depth +=
                count_of(&bare, &['{', '(', '[']) as i64 - count_of(&bare, &['}', ')', ']']) as i64;
            if !cv.trim().is_empty() {
                crate::textual::bare_update(&cv, &mut str_open);
                slines.push(SLine {
                    code: cv.trim_end().to_string(),
                    above: std::mem::take(&mut pending_above),
                    tail: None,
                    docs: std::mem::take(&mut pending_docs),
                    docs_form: std::mem::take(&mut docs_form),
                    docs_open: docs_open.take(),
                    docs_close: docs_close.take(),
                });
            }
            continue;
        }
        let mut changed = false;
        if in_block {
            if keep_block {
                out.push(line.clone());
                if line.contains("*/") {
                    in_block = false;
                    keep_block = false;
                }
                continue;
            }
            match line.find("*/") {
                Some(e) => {
                    let clean_close =
                        line[..e].trim().is_empty() && line[e + 2..].trim().is_empty();
                    if block_mode == 1 && intro_block && clean_close {
                        // standalone `*/` closing a clean module-doc block
                        intro_close = Some(line.clone());
                    } else if block_mode == 2 && docs_form == 1 && clean_close {
                        // standalone `*/` closing a clean item-doc block
                        docs_close = Some(line.clone());
                    } else {
                        if block_mode == 1 && intro_block {
                            intro_block = false;
                        }
                        if block_mode == 2 && docs_form != 0 {
                            docs_form = 0;
                        }
                        let t = line[..e].trim().to_string();
                        push_block_text(
                            t,
                            block_mode,
                            indent_col(&line),
                            &mut pending_above,
                            &mut pending_docs,
                            &mut intro,
                        );
                    }
                    line = line[e + 2..].to_string();
                    in_block = false;
                    block_mode = 0;
                    changed = true;
                }
                None => {
                    if block_mode == 1 && intro_block {
                        // inside a clean `/*!` block: keep the line verbatim
                        intro.push(line.clone());
                    } else if block_mode == 2 && docs_form == 1 {
                        // inside a clean `/** */` block: keep the line verbatim
                        pending_docs.push(line.clone());
                    } else {
                        let t = line.trim().to_string();
                        push_block_text(
                            t,
                            block_mode,
                            indent_col(&line),
                            &mut pending_above,
                            &mut pending_docs,
                            &mut intro,
                        );
                    }
                    continue;
                }
            }
        }
        let mut keep_whole = false;
        loop {
            let s = match line.find("/*") {
                Some(s) if blank_strings(&line).as_bytes().get(s) == Some(&b'/') => s,
                _ => break,
            };
            // A `/*` after a line-comment start is text, not a block opener
            // (doc lines cite URLs like `docs.rs/linked-hash-map/*/...`).
            if blank_strings(&line)[..s].contains("//") {
                break;
            }
            let standalone = line[..s].trim().is_empty();
            let after = &line[s + 2..];
            let mode = if after.starts_with('!') {
                1i64
            } else if after.starts_with('*') && !after.starts_with("*/") {
                2i64
            } else {
                0i64
            };
            let mstrip = if mode > 0 { 1 } else { 0 };
            match line[s + 2 + mstrip..].find("*/") {
                Some(rel) => {
                    // Plain (non-doc) block comments stay verbatim: a
                    // standalone one keeps its whole line, an inline one
                    // stays embedded in the code line. Only doc blocks
                    // (`/*!`, `/**`) are externalized.
                    // A doc block sharing its line with code (`/** d */ fn f()`)
                    // is kept in place like a plain one: externalizing it
                    // would split the line (docs/49 §13.3, p4).
                    let shares_line =
                        !standalone || !line[s + 4 + mstrip + rel..].trim().is_empty();
                    if mode == 0 || shares_line {
                        if standalone {
                            keep_whole = true;
                        }
                        break;
                    }
                    let txt = line[s + 2 + mstrip..s + 2 + mstrip + rel]
                        .trim()
                        .to_string();
                    if mode == 2 {
                        let clean_oneline = standalone
                            && line[s + 4 + mstrip + rel..].trim().is_empty()
                            && pending_docs.is_empty();
                        docs_form = if clean_oneline { 2 } else { 0 };
                    }
                    if mode == 1 && intro.is_empty() && slines.is_empty() {
                        flush_preamble(&mut out, &mut pending_above);
                    }
                    push_block_text(
                        txt,
                        mode,
                        indent_col(&line),
                        &mut pending_above,
                        &mut pending_docs,
                        &mut intro,
                    );
                    line = format!("{}{}", &line[..s], &line[s + 4 + mstrip + rel..]);
                    changed = true;
                }
                None => {
                    let txt = line[s + 2 + mstrip..].trim().to_string();
                    if standalone && mode == 0 {
                        // multi-line plain block comment: keep it whole
                        out.push(line.clone());
                        in_block = true;
                        keep_block = true;
                        keep_whole = true;
                        break;
                    }
                    if mode == 1 && intro.is_empty() && slines.is_empty() {
                        flush_preamble(&mut out, &mut pending_above);
                    }
                    if mode == 1 && standalone && txt.is_empty() && intro.is_empty() {
                        // clean `/*!` opener on its own line: remember the
                        // block form instead of pushing an empty intro line
                        intro_block = true;
                        intro_open = Some(line.clone());
                    } else if mode == 2 && standalone && txt.is_empty() && pending_docs.is_empty() {
                        // clean `/**` opener on its own line
                        docs_form = 1;
                        docs_open = Some(line.clone());
                    } else {
                        if mode == 1 {
                            intro_block = false;
                        }
                        if mode == 2 {
                            docs_form = 0;
                        }
                        push_block_text(
                            txt,
                            mode,
                            indent_col(&line),
                            &mut pending_above,
                            &mut pending_docs,
                            &mut intro,
                        );
                    }
                    line = line[..s].to_string();
                    in_block = true;
                    block_mode = mode;
                    changed = true;
                    break;
                }
            }
        }
        if keep_whole {
            if !keep_block {
                out.push(line.clone())
            }
            // a verbatim comment block now separates the pending notes from
            // their anchor; later blanks say nothing about their detachment
            for n in pending_above.iter_mut() {
                n.sealed = true
            }
            continue;
        }
        let t = line.trim();
        if safety_cont && t.starts_with("//") && !t.starts_with("///") {
            out.push(line.trim_end().to_string());
            continue;
        }
        safety_cont = false;
        if t.starts_with("//!") {
            if intro.is_empty() && !intro_block && slines.is_empty() {
                flush_preamble(&mut out, &mut pending_above);
            }
            // mixing `//!` lines with a `/*!` block falls back to line form
            intro_block = false;
            intro.push(doc_text(&t[3..]));
            continue;
        }
        if t.starts_with("///") && !t.starts_with("////") {
            // mixing `///` lines with a `/** */` block falls back to line form
            docs_form = 0;
            pending_docs.push(doc_text(&t[3..]));
            continue;
        }
        let (code, above, safety_tail, gap) = cut_line_comment(&line, true);
        let mut tail = None;
        if let Some(a) = above {
            if code.trim().is_empty() {
                pending_above.push(AboveNote {
                    text: a,
                    detached: false,
                    indent: indent_col(&line),
                    pre_docs: pending_docs.is_empty(),
                    pre_intro: intro.is_empty() && !intro_block && slines.is_empty(),
                    sealed: false,
                });
                changed = true;
            } else {
                tail = Some((a, gap));
                changed = true;
            }
        }
        let emit = if safety_tail.is_some() {
            line.trim_end().to_string()
        } else {
            code.clone()
        };
        if code.trim().is_empty() {
            if !changed && safety_tail.is_none() {
                if line.trim().is_empty() {
                    for n in pending_above.iter_mut() {
                        if !n.sealed {
                            n.detached = true
                        }
                    }
                }
                out.push(line.trim_end().to_string());
            } else if safety_tail.is_some() {
                out.push(emit);
                safety_cont = true;
                for n in pending_above.iter_mut() {
                    n.sealed = true
                }
            }
            continue;
        }
        out.push(emit);
        crate::textual::bare_update(&code, &mut str_open);
        slines.push(SLine {
            code: code.trim_end().to_string(),
            above: std::mem::take(&mut pending_above),
            tail,
            docs: std::mem::take(&mut pending_docs),
            docs_form: std::mem::take(&mut docs_form),
            docs_open: docs_open.take(),
            docs_close: docs_close.take(),
        });
        let d = crate::textual::macro_open_depth(&strip_lits(&code));
        if d > 0 {
            mac_depth = d
        }
    }
    // comments at the very end of the file have no code line to anchor to:
    // keep them inline rather than losing them
    for n in &pending_above {
        out.push(format!(
            "{}//{}",
            " ".repeat(n.indent),
            comment_body(&n.text)
        ));
    }
    if docs_form == 1 && !pending_docs.is_empty() {
        out.push("/**".to_string());
        out.extend(pending_docs.iter().cloned());
        out.push("*/".to_string());
    } else if docs_form == 2 && !pending_docs.is_empty() {
        for d in &pending_docs {
            out.push(format!("/** {d} */"));
        }
    } else {
        for d in &pending_docs {
            out.push(doc_line("///", d));
        }
    }
    Stripped {
        // a file holding nothing but module docs strips to an empty file,
        // not to one blank line (docs/49 §13.3, p0)
        text: if out.is_empty() {
            String::new()
        } else {
            format!("{}\n", out.join("\n"))
        },
        slines,
        intro,
        intro_block,
        intro_open,
        intro_close,
    }
}
pub(crate) fn join_raw(slines: &[SLine]) -> Vec<JoinedRaw> {
    let mut joined: Vec<JoinedRaw> = Vec::new();
    let mut buf: Option<JoinedRaw> = None;
    for (i, r) in slines.iter().enumerate() {
        let t = r.code.trim();
        match buf.as_mut() {
            None => {
                buf = Some(JoinedRaw {
                    text: t.to_string(),
                    lo: i,
                    hi: i,
                })
            }
            Some(b) => {
                let glue = if b.text.ends_with('(')
                    || t.starts_with(')')
                    || t.starts_with('.')
                    || t.starts_with(']')
                {
                    ""
                } else {
                    " "
                };
                b.text.push_str(glue);
                b.text.push_str(t);
                b.hi = i;
            }
        }
        let b = buf.as_ref().unwrap();
        let bare = strip_lits(&b.text);
        let depth = count_of(&bare, &['(', '[']) as i64 - count_of(&bare, &[')', ']']) as i64;
        let next = slines.get(i + 1).map(|r| r.code.trim()).unwrap_or("");
        let terminated = (ends_terminated(&bare) || next.starts_with('}') || next.is_empty())
            && !open_generics(&bare);
        if depth <= 0 && terminated {
            joined.push(buf.take().unwrap());
        }
    }
    if let Some(b) = buf {
        joined.push(b)
    }
    joined
}
/// An item header whose `<...>` generics are still open at the end of the
/// buffer (`impl<` / `    T: Debug,` / `> Display for W<T> {`): keep joining,
/// or the `,` ends the logical line and the impl loses its name.
fn open_generics(bare: &str) -> bool {
    static RE_HEAD: OnceLock<regex::Regex> = OnceLock::new();
    if !crate::textual::re(
        r"^(?:pub(?:\([^)]*\))?\s+)?(?:unsafe\s+)?(?:impl|fn|struct|enum|trait|union|type)\b",
        &RE_HEAD,
    )
    .is_match(bare.trim_start())
    {
        return false;
    }
    let b = bare.as_bytes();
    let mut depth = 0i64;
    for (i, c) in b.iter().enumerate() {
        match c {
            b'<' => depth += 1,
            b'>' if i > 0 && (b[i - 1] == b'-' || b[i - 1] == b'=') => {}
            b'>' => depth -= 1,
            b'{' | b';' if depth <= 0 => return false,
            _ => {}
        }
    }
    depth > 0
}
fn qualify_owner(stack: &[(String, i64, i64)], name: String) -> String {
    match stack.last() {
        Some((p, _, _)) => format!("{p}::{name}"),
        None => name,
    }
}
fn scope_mod_name(t: &str) -> Option<String> {
    static RE_MOD: OnceLock<regex::Regex> = OnceLock::new();
    crate::textual::re(
        r"^(?:#\[[^\]]*\]\s*)*(?:pub(?:\([^)]*\))?\s+)?(?:unsafe\s+)?mod\s+(\w+)",
        &RE_MOD,
    )
    .captures(t)
    .map(|c| c[1].to_string())
}
fn use_name(t: &str) -> Option<String> {
    static RE_USE: OnceLock<regex::Regex> = OnceLock::new();
    let cap = crate::textual::re(
        r"^(?:#\[[^\]]*\]\s*)*(?:pub(?:\([^)]*\))?\s+)?use\s+([\w:]+)",
        &RE_USE,
    )
    .captures(t)?;
    let path = cap[1].trim_end_matches(':').to_string();
    if path.is_empty() {
        return None;
    }
    Some(format!("use {}", path.rsplit("::").next().unwrap_or(&path)))
}
fn scope_is_trait(t: &str) -> bool {
    static RE_TRAIT: OnceLock<regex::Regex> = OnceLock::new();
    crate::textual::re(
        r"^(?:#\[[^\]]*\]\s*)*(?:pub(?:\([^)]*\))?\s+)?(?:unsafe\s+)?trait\s+\w+",
        &RE_TRAIT,
    )
    .is_match(t)
}
fn scope_is_enum(t: &str) -> bool {
    static RE_ENUM: OnceLock<regex::Regex> = OnceLock::new();
    crate::textual::re(
        r"^(?:#\[[^\]]*\]\s*)*(?:pub(?:\([^)]*\))?\s+)?enum\s+\w+",
        &RE_ENUM,
    )
    .is_match(t)
}
fn scope_is_struct(t: &str) -> bool {
    static RE_STRUCT: OnceLock<regex::Regex> = OnceLock::new();
    crate::textual::re(
        r"^(?:#\[[^\]]*\]\s*)*(?:pub(?:\([^)]*\))?\s+)?(?:struct|union)\s+\w+",
        &RE_STRUCT,
    )
    .is_match(t)
}
fn variant_name(t: &str) -> Option<String> {
    static RE_VAR: OnceLock<regex::Regex> = OnceLock::new();
    crate::textual::re(r"^(?:#\[[^\]]*\]\s*)*([A-Za-z_]\w*)", &RE_VAR)
        .captures(t)
        .map(|c| c[1].to_string())
}
fn field_name(t: &str) -> Option<String> {
    static RE_FIELD: OnceLock<regex::Regex> = OnceLock::new();
    crate::textual::re(
        r"^(?:#\[[^\]]*\]\s*)*(?:pub(?:\([^)]*\))?\s+)?(?:r#)?(\w+)\s*:",
        &RE_FIELD,
    )
    .captures(t)
    .map(|c| c[1].to_string())
}
pub(crate) fn owner_walk(joined: &[JoinedRaw]) -> Vec<(String, bool)> {
    let mut owners = Vec::new();
    let mut owner = String::new();
    let mut stack: Vec<(String, i64, i64)> = Vec::new();
    let mut depth0 = 0i64;
    // A scope-forming decl whose `{` sits on the NEXT logical line (rustfmt
    // wraps long where clauses that way) parks its label here; the brace line
    // completes the push.
    let mut pending_scope: Option<(String, i64)> = None;
    // Items declared inside a body are named under the item that owns the
    // body (`body_base`), or under a local impl/struct/fn that encloses them
    // (`body_stack`: label, depth before its `{`). Naming them under the
    // sticky `owner` chained siblings: `f::MIN_LEN::MAX_LEN` (docs/49 §9.2).
    let mut body_base = String::new();
    let mut body_stack: Vec<(String, i64)> = Vec::new();
    for j in joined {
        let t = j.text.trim();
        if let Some((label, kind)) = pending_scope.take() {
            if t.starts_with('{') {
                stack.push((label, depth0, kind));
            } else {
                let b = strip_lits(t);
                // still inside the wrapped where clause (further bounds)
                if !b.contains('{') && !b.contains('}') && !b.contains(';') {
                    pending_scope = Some((label, kind));
                }
            }
        }
        let mut resolved = false;
        let scope_depth = stack.last().map(|s| s.1 + 1).unwrap_or(0);
        let top_kind = stack.last().map(|s| s.2).unwrap_or(0);
        let bare = strip_lits(t);
        let net = count_of(&bare, &['{']) as i64 - count_of(&bare, &['}']) as i64;
        if depth0 == scope_depth && top_kind == 2 {
            if let Some(v) = variant_name(t) {
                let label = qualify_owner(&stack, v);
                owner = label.clone();
                resolved = true;
                // a struct-like variant scopes its named fields
                if net > 0 {
                    stack.push((label, depth0, 3))
                }
            }
        } else if depth0 == scope_depth && top_kind == 3 {
            if let Some(f) = field_name(t) {
                owner = qualify_owner(&stack, f);
                resolved = true;
            }
        } else if depth0 == scope_depth {
            let head = t
                .trim_start()
                .strip_prefix("unsafe ")
                .unwrap_or(t.trim_start());
            if let Some(ty) = impl_target(head) {
                let label = qualify_owner(&stack, ty);
                owner = label.clone();
                resolved = true;
                if net > 0 {
                    stack.push((label, depth0, 1))
                } else if !bare.contains('{') {
                    pending_scope = Some((label, 1))
                }
            } else if let Some(m) = scope_mod_name(t) {
                let label = qualify_owner(&stack, m);
                owner = label.clone();
                resolved = true;
                if net > 0 {
                    stack.push((label, depth0, 0))
                } else if !bare.contains('{') && !bare.ends_with(';') {
                    pending_scope = Some((label, 0))
                }
            } else if let Some(name) = decl_name(t) {
                let label = qualify_owner(&stack, name);
                owner = label.clone();
                resolved = true;
                let kind = if scope_is_trait(t) {
                    Some(1)
                } else if scope_is_enum(t) {
                    Some(2)
                } else if scope_is_struct(t) {
                    Some(3)
                } else {
                    None
                };
                if let Some(kind) = kind {
                    if net > 0 {
                        stack.push((label, depth0, kind))
                    } else if !bare.contains('{') && !bare.ends_with(';') {
                        pending_scope = Some((label, kind))
                    }
                }
            } else if let Some(mac) = macro_rules_name(t) {
                owner = qualify_owner(&stack, mac);
                resolved = true;
            } else if let Some(u) = use_name(t) {
                owner = qualify_owner(&stack, u);
                resolved = true;
            }
        } else if depth0 > scope_depth && !owner.is_empty() {
            // an item declared inside a body (fn-local struct/enum/const/
            // impl): label it under the enclosing item so its docs have a home
            let base = body_stack
                .last()
                .map(|s| s.0.clone())
                .unwrap_or_else(|| body_base.clone());
            let head = t
                .trim_start()
                .strip_prefix("unsafe ")
                .unwrap_or(t.trim_start());
            let label = if let Some(ty) = impl_target(head) {
                Some(format!("{base}::{ty}"))
            } else {
                decl_name(t)
                    .or_else(|| macro_rules_name(t))
                    .map(|name| format!("{base}::{name}"))
            };
            if let Some(label) = label {
                owner = label.clone();
                resolved = true;
                if net > 0 {
                    body_stack.push((label, depth0));
                }
            }
        }
        if resolved && depth0 == scope_depth {
            body_base = owner.clone();
            body_stack.clear();
        }
        owners.push((owner.clone(), resolved));
        depth0 += net;
        while let Some((_, od)) = body_stack.last() {
            if depth0 <= *od {
                body_stack.pop();
            } else {
                break;
            }
        }
        while let Some((_, od, _)) = stack.last() {
            if depth0 <= *od {
                stack.pop();
            } else {
                break;
            }
        }
    }
    owners
}
fn phys_keys(
    slines: &[SLine],
    joined: &[JoinedRaw],
    owners: &[(String, bool)],
) -> Vec<(String, String, usize)> {
    let mut shadows: HashMap<String, Vec<String>> = HashMap::new();
    let mut keys = vec![(String::new(), String::new(), 0usize); slines.len()];
    for (k, j) in joined.iter().enumerate() {
        for i in j.lo..=j.hi {
            let anchor = slines[i].code.trim().to_string();
            let owner = owners[k].0.clone();
            let shadow = shadows.entry(owner.clone()).or_default();
            shadow.push(anchor.clone());
            let nth = shadow.iter().filter(|l| **l == anchor).count();
            keys[i] = (owner, anchor, nth);
        }
    }
    keys
}
/// One item's doc block as it goes to the ledger.
pub(crate) struct DocOut {
    pub name: String,
    pub body: Vec<String>,
    pub form: u8,
    /// opener / closer of a block form, when they differ from the default
    /// `{ind}/**` / `{ind}*/` (a ` * ` gutter closes with ` */`)
    pub open: Option<String>,
    pub close: Option<String>,
    /// attribute lines that sit above the docs (`#[cfg(x)]` then `/// d`);
    /// 0, the default, puts the docs above every attribute
    pub attrs_above: usize,
}
/// A logical line made only of attributes (`#[a] #[b(..)]`), or the first
/// line of one that continues (`#[cfg_attr(`). `#[allow(x)] A,` is not.
pub(crate) fn attr_only(t: &str) -> bool {
    if !t.trim_start().starts_with("#[") {
        return false;
    }
    let mut rest = strip_lits(t.trim());
    loop {
        let r = rest.trim_start();
        if r.is_empty() {
            return true;
        }
        if !r.starts_with("#[") {
            return false;
        }
        let b = r.as_bytes();
        let mut depth = 0i64;
        let mut end = None;
        for (i, c) in b.iter().enumerate() {
            match c {
                b'[' | b'(' | b'{' => depth += 1,
                b']' | b')' | b'}' => {
                    depth -= 1;
                    if depth == 0 {
                        end = Some(i + 1);
                        break;
                    }
                }
                _ => {}
            }
        }
        match end {
            Some(e) => rest = r[e..].to_string(),
            None => return true,
        }
    }
}
/// Number of attribute-only logical lines right above joined line `k`.
fn attr_run(joined: &[JoinedRaw], k: usize) -> usize {
    let mut kk = k;
    while kk > 0 && attr_only(&joined[kk - 1].text) {
        kk -= 1
    }
    k - kk
}
fn collect_strip(
    slines: &[SLine],
    has_intro: bool,
) -> (Vec<LedgerEntry>, Vec<DocOut>) {
    let joined = join_raw(slines);
    let owners = owner_walk(&joined);
    let keys = phys_keys(slines, &joined, &owners);
    let mut entries = Vec::new();
    let mut docs: Vec<DocOut> = Vec::new();
    let mut doc_pool: Vec<String> = Vec::new();
    let mut doc_pool_form: u8 = 0;
    let mut doc_pool_open: Option<String> = None;
    let mut doc_pool_close: Option<String> = None;
    // joined line whose physical line the pooled docs sit above
    let mut doc_pool_at = 0usize;
    // Items redeclared under a different cfg (std/no_std variants) share an
    // owner label; the n-th declaration gets an `#n` shadow so its docs can
    // find their way back to the right one.
    let mut decl_occ: HashMap<String, usize> = HashMap::new();
    for (k, j) in joined.iter().enumerate() {
        let (owner, resolved) = &owners[k];
        if *resolved {
            *decl_occ.entry(owner.clone()).or_default() += 1;
        }
        for i in j.lo..=j.hi {
            if !slines[i].docs.is_empty() {
                if doc_pool.is_empty() {
                    doc_pool_at = k;
                }
                doc_pool_form = slines[i].docs_form;
                doc_pool_open = slines[i].docs_open.clone();
                doc_pool_close = slines[i].docs_close.clone();
            }
            doc_pool.extend(slines[i].docs.iter().cloned());
        }
        if *resolved && !doc_pool.is_empty() {
            let n = decl_occ[owner];
            let name = if n > 1 {
                format!("{owner}#{n}")
            } else {
                owner.clone()
            };
            let ind = indent_of(&slines[j.lo].code);
            let form = std::mem::take(&mut doc_pool_form);
            let (open, close) = (doc_pool_open.take(), doc_pool_close.take());
            let differs = |raw: Option<String>, dflt: String| raw.filter(|r| *r != dflt);
            let (open, close) = if form == 1 {
                (differs(open, format!("{ind}/**")), differs(close, format!("{ind}*/")))
            } else {
                (None, None)
            };
            let run = attr_run(&joined, k);
            docs.push(DocOut {
                name,
                body: std::mem::take(&mut doc_pool),
                form,
                open,
                close,
                attrs_above: run.saturating_sub(k - doc_pool_at),
            });
        } else if !*resolved && !doc_pool.is_empty() && !t_is_attr(&j.text) {
            doc_pool.clear();
            eprintln!(
                "strip: dropping doc lines with no owner near `{}`",
                j.text.trim().chars().take(60).collect::<String>()
            );
        }
        for i in j.lo..=j.hi {
            let (o, anchor, nth) = &keys[i];
            let sec = if o.is_empty() {
                "(mod)".to_string()
            } else {
                o.clone()
            };
            for n in &slines[i].above {
                let base = if n.detached { "float" } else { "above" };
                // `^` marks a comment that sat before the item's doc block or
                // before the module docs, so restore keeps it above them.
                let pre_mark =
                    if (n.pre_docs && !slines[i].docs.is_empty()) || (n.pre_intro && has_intro) {
                        "^"
                    } else {
                        ""
                    };
                // A comment indented differently from its anchor carries the
                // difference as `above+4` / `above-2` so restore can put it
                // back at its own column, not the anchor's.
                let delta = n.indent as i64 - indent_col(&slines[i].code) as i64;
                let kind = if delta != 0 {
                    format!("{base}{pre_mark}{delta:+}")
                } else {
                    format!("{base}{pre_mark}")
                };
                entries.push(LedgerEntry {
                    owner: sec.clone(),
                    kind,
                    anchor: anchor.clone(),
                    nth: *nth,
                    text: n.text.clone(),
                });
            }
            if let Some((tl, gap)) = &slines[i].tail {
                // alignment padding beyond the single default space is kept
                // as a `tail+N` delta
                let delta = *gap as i64 - 1;
                let kind = if delta != 0 {
                    format!("tail{delta:+}")
                } else {
                    "tail".to_string()
                };
                entries.push(LedgerEntry {
                    owner: sec.clone(),
                    kind,
                    anchor: anchor.clone(),
                    nth: *nth,
                    text: tl.clone(),
                });
            }
        }
    }
    (entries, docs)
}
fn t_is_attr(t: &str) -> bool {
    t.trim_start().starts_with("#[")
}
/// In-memory marker for a doc line whose text follows `///` (or `//!`)
/// with no space, as in `///\tcode` (regex-syntax `hir/mod.rs`). The
/// ledger spells it `\^`; restore then emits no separator (docs/49 §9.1).
pub(crate) const NOSP: char = '\u{1}';
/// Text of a `///`/`//!` line after its marker: one separating space is
/// dropped; a non-empty text with no space gets [`NOSP`].
fn doc_text(rest: &str) -> String {
    match rest.strip_prefix(' ') {
        Some(r) => r.to_string(),
        None if rest.is_empty() => String::new(),
        None => format!("{NOSP}{rest}"),
    }
}
/// Inverse of [`doc_text`]: `prefix` is `///` or `//!` with its indent.
fn doc_line(prefix: &str, d: &str) -> String {
    if d.is_empty() {
        prefix.to_string()
    } else if let Some(r) = d.strip_prefix(NOSP) {
        format!("{prefix}{r}")
    } else {
        format!("{prefix} {d}")
    }
}
fn esc(l: &str) -> String {
    if let Some(r) = l.strip_prefix(NOSP) {
        return format!("\\^{r}");
    }
    if l.is_empty() {
        return "\\".to_string();
    }
    if l.starts_with('#') || l.starts_with('~') || l.starts_with('\\') {
        format!("\\{l}")
    } else {
        l.to_string()
    }
}
fn unesc(l: &str) -> String {
    if let Some(r) = l.strip_prefix("\\^") {
        return format!("{NOSP}{r}");
    }
    if l.starts_with('\\') {
        l[1..].to_string()
    } else {
        l.to_string()
    }
}
fn render_strip_sidecar(
    mod_name: &str,
    intro: &[String],
    intro_block: bool,
    intro_open: &Option<String>,
    intro_close: &Option<String>,
    docs: &[DocOut],
    entries: &[LedgerEntry],
) -> String {
    if intro.is_empty() && docs.is_empty() && entries.is_empty() {
        return String::new();
    }
    let mut owners: Vec<String> = docs.iter().map(|d| d.name.clone()).collect();
    for e in entries {
        if !owners.iter().any(|n| *n == e.owner) {
            owners.push(e.owner.clone())
        }
    }
    let mut doc = format!("# {mod_name}\n~ ledger: {LEDGER_VERSION}\n");
    if intro_block {
        doc.push_str("\n~ form: block\n");
        if let Some(o) = intro_open.as_ref().filter(|o| *o != "/*!") {
            doc.push_str(&format!("~ open: {o}\n"));
        }
        if let Some(c) = intro_close.as_ref().filter(|c| *c != "*/") {
            doc.push_str(&format!("~ close: {c}\n"));
        }
    }
    for l in intro {
        doc.push('\n');
        doc.push_str(&esc(l));
    }
    if !intro.is_empty() {
        doc.push('\n')
    }
    for name in &owners {
        doc.push_str(&format!("\n## {name}\n\n"));
        let mut had_docs = false;
        for d in docs {
            if d.name == *name {
                if d.form == 1 {
                    doc.push_str("~ form: block\n");
                } else if d.form == 2 {
                    doc.push_str("~ form: inline\n");
                }
                if let Some(o) = &d.open {
                    doc.push_str(&format!("~ open: {o}\n"));
                }
                if let Some(c) = &d.close {
                    doc.push_str(&format!("~ close: {c}\n"));
                }
                if d.attrs_above > 0 {
                    doc.push_str(&format!("~ attrs-above: {}\n", d.attrs_above));
                }
                for l in &d.body {
                    doc.push_str(&esc(l));
                    doc.push('\n');
                }
                had_docs = true;
            }
        }
        let sec: Vec<&LedgerEntry> = entries.iter().filter(|e| e.owner == *name).collect();
        if !sec.is_empty() {
            if had_docs {
                doc.push('\n')
            }
            for e in sec {
                let suffix = if e.nth > 1 {
                    format!("#{}", e.nth)
                } else {
                    String::new()
                };
                doc.push_str(&format!(
                    "~ {} `{}`{}: {}\n",
                    e.kind, e.anchor, suffix, e.text
                ));
            }
        }
    }
    doc
}
pub(crate) struct Section {
    pub owner: String,
    pub docs: Vec<String>,
    /// doc form: 0 = `///` lines, 1 = multi-line `/** */`, 2 = one-line `/** */`
    pub docs_form: u8,
    pub open: Option<String>,
    pub close: Option<String>,
    pub attrs_above: usize,
    pub notes: Vec<(String, String, usize, String)>,
}
/// Opener / closer of a `/*!` module-doc block, when not `/*!` / `*/`.
#[derive(Default)]
pub(crate) struct IntroMeta {
    pub open: Option<String>,
    pub close: Option<String>,
}
fn parse_note(l: &str) -> Option<(String, String, usize, String)> {
    let rest = l.strip_prefix("~ ")?;
    let sp = rest.find(' ')?;
    let kind = rest[..sp].to_string();
    let rem = rest[sp + 1..].strip_prefix('`')?;
    // The anchor ends at the first `` ` `` followed by `:` or `#n:`. Scanning
    // from the left matters: the comment text is prose and may well contain
    // `` `: `` itself (inline code like `` `:elorw` ``), while a backtick
    // inside the anchor (a code line) is far rarer.
    for (h, _) in rem.match_indices('`') {
        let after = &rem[h + 1..];
        if let Some(text) = after.strip_prefix(':') {
            let text = text.strip_prefix(' ').unwrap_or(text).to_string();
            return Some((kind, rem[..h].to_string(), 1, text));
        }
        if let Some(shadow) = after.strip_prefix('#') {
            if let Some(c) = shadow.find(':') {
                if c > 0 && shadow[..c].chars().all(|ch| ch.is_ascii_digit()) {
                    let nth: usize = shadow[..c].parse().ok()?;
                    let text = shadow[c + 1..]
                        .strip_prefix(' ')
                        .unwrap_or(&shadow[c + 1..])
                        .to_string();
                    return Some((kind, rem[..h].to_string(), nth, text));
                }
            }
        }
    }
    None
}
/// Ledger format version, written as `~ ledger: N` on the line after the
/// title. Ledgers without the line are version 1 (before 2026-12-19).
/// Version 2 changed owner names (`r`-prefixed fields, impls whose generics
/// hold `->`, fn-local items) and added the `\^` no-space doc marker, so a
/// version-1 ledger no longer matches this tool's owners (docs/49 §10.3).
/// Version 3 (2026-12-19, docs/49 §14) added `~ open:` / `~ close:` /
/// `~ attrs-above:` and joins item headers with multi-line generics, which
/// renames the items under such impls.
pub(crate) const LEDGER_VERSION: u32 = 3;
/// The format version a ledger declares (1 when it declares none).
pub(crate) fn ledger_version(s: &str) -> Option<u32> {
    match s.lines().nth(1).and_then(|l| l.strip_prefix("~ ledger: ")) {
        Some(v) => v.trim().parse().ok(),
        None => Some(1),
    }
}
pub(crate) fn parse_strip_sidecar(s: &str) -> (Vec<String>, bool, Vec<Section>, IntroMeta) {
    let mut meta = IntroMeta::default();
    let mut intro = Vec::new();
    let mut intro_block = false;
    let mut sections: Vec<Section> = Vec::new();
    let mut in_intro = true;
    for (i, l) in s.lines().enumerate() {
        if i == 0 && l.starts_with("# ") {
            continue;
        }
        if i == 1 && l.starts_with("~ ledger: ") {
            continue;
        }
        if let Some(name) = l.strip_prefix("## ") {
            sections.push(Section {
                owner: name.trim().to_string(),
                docs: Vec::new(),
                docs_form: 0,
                open: None,
                close: None,
                attrs_above: 0,
                notes: Vec::new(),
            });
            in_intro = false;
            continue;
        }
        if in_intro {
            if l == "~ form: block" && intro.is_empty() {
                intro_block = true;
            } else if let (Some(o), true) = (l.strip_prefix("~ open: "), intro.is_empty()) {
                meta.open = Some(o.to_string());
            } else if let (Some(c), true) = (l.strip_prefix("~ close: "), intro.is_empty()) {
                meta.close = Some(c.to_string());
            } else if !l.is_empty() {
                intro.push(unesc(l))
            }
            continue;
        }
        let sec = match sections.last_mut() {
            Some(s) => s,
            None => continue,
        };
        if sec.docs.is_empty() && sec.notes.is_empty() {
            if l == "~ form: block" {
                sec.docs_form = 1;
                continue;
            }
            if l == "~ form: inline" {
                sec.docs_form = 2;
                continue;
            }
            if let Some(o) = l.strip_prefix("~ open: ") {
                sec.open = Some(o.to_string());
                continue;
            }
            if let Some(c) = l.strip_prefix("~ close: ") {
                sec.close = Some(c.to_string());
                continue;
            }
            if let Some(n) = l.strip_prefix("~ attrs-above: ") {
                if let Ok(n) = n.trim().parse() {
                    sec.attrs_above = n;
                    continue;
                }
            }
        }
        if l.starts_with("~ ") {
            if let Some(n) = parse_note(l) {
                sec.notes.push(n);
                continue;
            }
        }
        if !l.trim().is_empty() {
            sec.docs.push(unesc(l))
        }
    }
    (intro, intro_block, sections, meta)
}
pub(crate) fn code_lines_of(stripped: &str) -> (Vec<SLine>, Vec<usize>) {
    let mut slines = Vec::new();
    let mut phys = Vec::new();
    let mut str_open = false;
    let mut in_safety_block = false;
    for (i, line) in stripped.lines().enumerate() {
        if str_open {
            let l = line.to_string();
            crate::textual::bare_update(&l, &mut str_open);
            slines.push(SLine {
                code: l.trim_end().to_string(),
                above: Vec::new(),
                tail: None,
                docs: Vec::new(),
                docs_form: 0,
                docs_open: None,
                docs_close: None,
            });
            phys.push(i);
            continue;
        }
        if in_safety_block {
            if line.contains("*/") {
                in_safety_block = false
            }
            continue;
        }
        let t = line.trim();
        if t.starts_with("/*") {
            if !line.contains("*/") {
                in_safety_block = true
            }
            continue;
        }
        let (code, _, _, _) = cut_line_comment(line, true);
        if code.trim().is_empty() {
            continue;
        }
        crate::textual::bare_update(&code, &mut str_open);
        slines.push(SLine {
            code: code.trim_end().to_string(),
            above: Vec::new(),
            tail: None,
            docs: Vec::new(),
            docs_form: 0,
            docs_open: None,
            docs_close: None,
        });
        phys.push(i);
    }
    (slines, phys)
}
fn indent_of(l: &str) -> String {
    l[..l.len() - l.trim_start().len()].to_string()
}
/// `above^+4` → ("above", pre-docs, +4); both suffixes are optional.
fn split_kind_delta(kind: &str) -> (&str, bool, i64) {
    let (head, delta) = match kind.find(['+', '-']) {
        Some(pos) => match kind[pos..].parse::<i64>() {
            Ok(d) => (&kind[..pos], d),
            Err(_) => (kind, 0),
        },
        None => (kind, 0),
    };
    match head.strip_suffix('^') {
        Some(base) => (base, true, delta),
        None => (head, false, delta),
    }
}
pub(crate) fn split_owner_shadow(owner: &str) -> (String, usize) {
    if let Some(pos) = owner.rfind('#') {
        if pos > 0
            && !owner[pos + 1..].is_empty()
            && owner[pos + 1..].bytes().all(|b| b.is_ascii_digit())
        {
            return (owner[..pos].to_string(), owner[pos + 1..].parse().unwrap());
        }
    }
    (owner.to_string(), 1)
}
fn restore_source(stripped: &str, sidecar: &str) -> String {
    let (intro, intro_block, sections, imeta) = parse_strip_sidecar(sidecar);
    let lines: Vec<String> = stripped.lines().map(String::from).collect();
    let (slines, phys) = code_lines_of(stripped);
    let joined = join_raw(&slines);
    let owners = owner_walk(&joined);
    let keys = phys_keys(&slines, &joined, &owners);
    // rank orders insertions sharing a line: preamble comments (0) go above
    // the doc block (1); ordinary comments (2) go below it.
    let mut by_line: HashMap<usize, Vec<(u8, String)>> = HashMap::new();
    let mut tails: Vec<(usize, String, i64)> = Vec::new();
    // which physical lines are comments (incl. whole kept `/* */` blocks), so
    // the placement walk skips a block as one unit instead of stopping — or
    // worse, landing — inside it
    let cmap: Vec<bool> = {
        let mut map = vec![false; lines.len()];
        let mut in_blk = false;
        for (i, l) in lines.iter().enumerate() {
            let t = l.trim();
            if in_blk {
                map[i] = true;
                if t.contains("*/") {
                    in_blk = false;
                }
            } else if t.starts_with("/*") {
                map[i] = true;
                if !t.contains("*/") {
                    in_blk = true;
                }
            } else if t.starts_with("//") {
                map[i] = true;
            }
        }
        map
    };
    // Where the module docs go: below any preamble comment block kept inline
    // in the stripped file, past one separating blank.
    let islot = {
        let mut islot = 0;
        while islot < lines.len() && cmap[islot] {
            islot += 1;
        }
        if islot > 0 && islot < lines.len() && lines[islot].trim().is_empty() {
            islot += 1;
        }
        islot
    };
    let has_intro = !intro.is_empty() || intro_block;
    for sec in &sections {
        // `owner#n` targets the n-th declaration sharing that label (cfg
        // std/no_std twins); a bare owner is occurrence 1.
        let (base_owner, occ) = split_owner_shadow(&sec.owner);
        let match_owner = if base_owner == "(mod)" {
            String::new()
        } else {
            base_owner.clone()
        };
        if !sec.docs.is_empty() {
            if let Some(k) = (0..joined.len())
                .filter(|k| owners[*k].1 && owners[*k].0 == match_owner)
                .nth(occ - 1)
            {
                // Docs go above the item's attributes; walk joined lines so a
                // multi-line `#[cfg_attr(...)]` is skipped as one unit.
                // `attrs-above` keeps that many attribute lines above the docs.
                let run = attr_run(&joined, k);
                let kk = k - run + sec.attrs_above.min(run);
                let mut p = phys[joined[kk].lo];
                let ind = indent_of(&lines[phys[joined[k].lo]]);
                while sec.attrs_above == 0 && p > 0 && attr_only(&lines[p - 1]) {
                    p -= 1
                }
                let slot = by_line.entry(p).or_default();
                if sec.docs_form == 1 {
                    // reproduce the original `/** ... */` block form; inner
                    // lines were captured verbatim
                    let open = sec.open.clone().unwrap_or(format!("{ind}/**"));
                    let close = sec.close.clone().unwrap_or(format!("{ind}*/"));
                    slot.push((1, open));
                    for d in &sec.docs {
                        slot.push((1, d.clone()));
                    }
                    slot.push((1, close));
                } else if sec.docs_form == 2 {
                    for d in &sec.docs {
                        slot.push((1, format!("{ind}/** {d} */")));
                    }
                } else {
                    for d in &sec.docs {
                        slot.push((
                            1,
                            doc_line(&format!("{ind}///"), d),
                        ));
                    }
                }
            } else {
                eprintln!("restore: no target for docs of `{}`", sec.owner);
            }
        }
        for (kind, anchor, nth, text) in &sec.notes {
            let hit = (0..slines.len())
                .find(|i| keys[*i].0 == match_owner && keys[*i].1 == *anchor && keys[*i].2 == *nth);
            let i = match hit {
                Some(i) => i,
                None => {
                    eprintln!(
                        "restore: unresolved anchor `{}` (owner {})",
                        anchor, sec.owner
                    );
                    continue;
                }
            };
            let (kbase, pre, delta) = split_kind_delta(kind);
            let mut p = phys[i];
            if kbase == "tail" {
                tails.push((p, text.clone(), delta));
            } else {
                let ind = if delta == 0 {
                    indent_of(&lines[p])
                } else {
                    " ".repeat((indent_of(&lines[p]).len() as i64 + delta).max(0) as usize)
                };
                while p > 0 && cmap[p - 1] {
                    p -= 1
                }
                // cross a blank run only when more comment lines sit above it
                // (comment → kept block → blank → anchor layouts)
                loop {
                    let mut q = p;
                    while q > 0 && lines[q - 1].trim().is_empty() {
                        q -= 1
                    }
                    // never climb into the preamble above the module docs
                    // (docs/49 §14: preamble, `//!`, blank, comment, item)
                    if q < p && q > 0 && cmap[q - 1] && !(has_intro && q <= islot) {
                        p = q;
                        while p > 0 && cmap[p - 1] {
                            p -= 1
                        }
                    } else {
                        break;
                    }
                }
                if kbase == "float" && p > 0 && lines[p - 1].trim().is_empty() {
                    p -= 1
                }
                by_line.entry(p).or_default().push((
                    if pre { 0 } else { 2 },
                    format!("{ind}//{}", comment_body(text)),
                ));
            }
        }
    }
    let mut intro_lines: Vec<String> = Vec::new();
    if intro_block {
        intro_lines.push(imeta.open.unwrap_or("/*!".to_string()));
        intro_lines.extend(intro.iter().cloned());
        intro_lines.push(imeta.close.unwrap_or("*/".to_string()));
    } else {
        for l in &intro {
            intro_lines.push(doc_line("//!", l));
        }
    }
    let mut out = String::new();
    if lines.is_empty() {
        for l in &intro_lines {
            out.push_str(l);
            out.push('\n');
        }
    } else if !intro_lines.is_empty() {
        let slot = by_line.entry(islot).or_default();
        for l in intro_lines.iter().rev() {
            slot.insert(0, (1, l.clone()));
        }
    }
    let tail_map: HashMap<usize, Vec<(String, i64)>> = {
        let mut m: HashMap<usize, Vec<(String, i64)>> = HashMap::new();
        for (p, t, d) in tails {
            m.entry(p).or_default().push((t, d))
        }
        m
    };
    for (i, l) in lines.iter().enumerate() {
        if let Some(v) = by_line.get_mut(&i) {
            v.sort_by_key(|(rank, _)| *rank);
            for (_, t) in v {
                out.push_str(t.as_str());
                out.push('\n');
            }
        }
        out.push_str(l);
        if let Some(ts) = tail_map.get(&i) {
            for (t, d) in ts {
                let pad = " ".repeat((1 + d).max(0) as usize);
                out.push_str(&format!("{pad}//{}", comment_body(t)));
            }
        }
        out.push('\n');
    }
    out
}
fn ast_equal_mod_docs(a: &str, b: &str) -> Result<bool, Box<dyn Error>> {
    let fa = syn::parse_file(a)?;
    let fb = syn::parse_file(b)?;
    let ta = strip_token_docs(quote::ToTokens::to_token_stream(&fa));
    let tb = strip_token_docs(quote::ToTokens::to_token_stream(&fb));
    Ok(ta.to_string() == tb.to_string())
}
pub(crate) fn rs_names(dir: &str) -> Result<Vec<String>, Box<dyn Error>> {
    // Relative stems, subdirectories included: `src/de/mod.rs` under `src`
    // comes back as `de/mod`, so callers can keep using `{dir}/{name}.rs`.
    fn walk(dir: &str, prefix: &str, names: &mut Vec<String>) -> Result<(), Box<dyn Error>> {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let p = entry.path();
            // Symlinks are skipped: crates use them to alias whole source
            // trees (serde's `src/core -> ../../serde_core/src`) and
            // following one would duplicate output or loop.
            if entry.file_type()?.is_symlink() {
                continue;
            }
            let file_name = p.file_name().unwrap().to_string_lossy().to_string();
            if p.is_dir() {
                walk(
                    &p.to_string_lossy(),
                    &format!("{prefix}{file_name}/"),
                    names,
                )?;
            } else if p.extension().map(|e| e == "rs").unwrap_or(false) {
                let stem = p.file_stem().unwrap().to_string_lossy();
                names.push(format!("{prefix}{stem}"));
            }
        }
        Ok(())
    }
    let mut names = Vec::new();
    walk(dir, "", &mut names)?;
    names.sort();
    Ok(names)
}
fn ensure_parent(path: &str) -> Result<(), Box<dyn Error>> {
    if let Some(parent) = std::path::Path::new(path).parent() {
        fs::create_dir_all(parent)?;
    }
    Ok(())
}
pub fn strip_dir(src_dir: &str, out_dir: &str) -> Result<(), Box<dyn Error>> {
    fs::create_dir_all(out_dir)?;
    let mut bad = 0;
    for name in rs_names(src_dir)? {
        let src = fs::read_to_string(format!("{src_dir}/{name}.rs"))?;
        let st = strip_source(&src);
        let (entries, docs) = collect_strip(&st.slines, !st.intro.is_empty());
        ensure_parent(&format!("{out_dir}/{name}.rs"))?;
        fs::write(format!("{out_dir}/{name}.rs"), &st.text)?;
        let sc = render_strip_sidecar(
            &name,
            &st.intro,
            st.intro_block,
            &st.intro_open,
            &st.intro_close,
            &docs,
            &entries,
        );
        if !sc.is_empty() {
            fs::write(format!("{out_dir}/{name}.doc.md"), sc)?;
        }
        let status = match ast_equal_mod_docs(&src, &st.text) {
            Ok(true) => "AST-VERIFIED".to_string(),
            Ok(false) => {
                bad += 1;
                "AST-MISMATCH".to_string()
            }
            // The original may be beyond syn (macro-heavy crates): skip then.
            // But if the original parses and the stripped text does not,
            // strip broke the code (docs/49 §4.2).
            Err(e) if syn::parse_file(&src).is_ok() => {
                bad += 1;
                format!("AST-MISMATCH (stripped output does not parse: {e})")
            }
            Err(e) => format!("AST-SKIP ({e})"),
        };
        eprintln!("strip {name}.rs: {status}");
    }
    if bad > 0 {
        return Err(format!("{bad} file(s) failed AST verification").into());
    }
    Ok(())
}
pub fn restore_dir(src_dir: &str, out_dir: &str) -> Result<(), Box<dyn Error>> {
    // Refuse ledgers of another format version before writing anything:
    // owners are matched by name, and a mismatch would silently drop or
    // misplace comments (docs/49 §10.3).
    let mut foreign = Vec::new();
    for name in rs_names(src_dir)? {
        let sc = fs::read_to_string(format!("{src_dir}/{name}.doc.md")).unwrap_or_default();
        if sc.is_empty() {
            continue;
        }
        match ledger_version(&sc) {
            Some(LEDGER_VERSION) => {}
            Some(v) => foreign.push(format!("{name}.doc.md (version {v})")),
            None => foreign.push(format!("{name}.doc.md (unreadable version line)")),
        }
    }
    if !foreign.is_empty() {
        return Err(format!(
            "refusing to restore: {} ledger(s) are not format version {LEDGER_VERSION}: {}. \
             Restore them with the tatamu that stripped them, or strip the original sources again.",
            foreign.len(),
            foreign.join(", ")
        )
        .into());
    }
    fs::create_dir_all(out_dir)?;
    for name in rs_names(src_dir)? {
        let stripped = fs::read_to_string(format!("{src_dir}/{name}.rs"))?;
        let sidecar = fs::read_to_string(format!("{src_dir}/{name}.doc.md")).unwrap_or_default();
        let restored = if sidecar.is_empty() {
            stripped
        } else {
            restore_source(&stripped, &sidecar)
        };
        ensure_parent(&format!("{out_dir}/{name}.rs"))?;
        fs::write(format!("{out_dir}/{name}.rs"), restored)?;
        eprintln!("restore {name}.rs");
    }
    Ok(())
}
pub fn roundtrip_dir(src_dir: &str, work_dir: &str) -> Result<(), Box<dyn Error>> {
    let s1 = format!("{work_dir}/strip1");
    let rest = format!("{work_dir}/restored");
    let s2 = format!("{work_dir}/strip2");
    strip_dir(src_dir, &s1)?;
    restore_dir(&s1, &rest)?;
    strip_dir(&rest, &s2)?;
    let mut fix_bad = 0;
    let mut exact = 0;
    let mut total = 0;
    let mut inline_bad = 0;
    let mut owner_unknown = 0;
    for name in rs_names(src_dir)? {
        total += 1;
        // Guarantees check (docs/49 §4.4): SAFETY comments and plain block
        // comments must still be inline in the stripped file.
        {
            let orig = fs::read_to_string(format!("{src_dir}/{name}.rs"))?;
            let stripped = fs::read_to_string(format!("{s1}/{name}.rs"))?;
            let (so, po) = crate::oracle::inline_counts(&orig);
            let (ss, ps) = crate::oracle::inline_counts(&stripped);
            if so != ss || po != ps {
                inline_bad += 1;
                println!(
                    "inline {name}.rs: SAFETY lines {so}->{ss}, plain /* {po}->{ps}"
                );
            }
            // Owner check (docs/49 §4.3): every ledger section must name an
            // item path that syn finds in the original, independently of
            // the line-based owner walk shared by strip, restore and lens.
            let sc = fs::read_to_string(format!("{s1}/{name}.doc.md")).unwrap_or_default();
            if let (Some(paths), false) = (crate::oracle::item_paths(&orig), sc.is_empty()) {
                let (_, _, sections, _) = parse_strip_sidecar(&sc);
                for sec in sections {
                    let (base, _) = split_owner_shadow(&sec.owner);
                    if base.is_empty()
                        || base == "(mod)"
                        || base.rsplit("::").next().unwrap_or("").starts_with("use ")
                    {
                        continue;
                    }
                    if !paths.contains(&base) {
                        owner_unknown += 1;
                        println!("owner {name}.rs: `{base}` is not an item path");
                    }
                }
            }
        }
        let a = fs::read_to_string(format!("{s1}/{name}.rs"))?;
        let b = fs::read_to_string(format!("{s2}/{name}.rs"))?;
        let da = fs::read_to_string(format!("{s1}/{name}.doc.md")).unwrap_or_default();
        let db = fs::read_to_string(format!("{s2}/{name}.doc.md")).unwrap_or_default();
        let fp = a == b && da == db;
        if !fp {
            fix_bad += 1
        }
        let orig = fs::read_to_string(format!("{src_dir}/{name}.rs"))?;
        let restored = fs::read_to_string(format!("{rest}/{name}.rs"))?;
        if orig == restored {
            exact += 1
        }
        println!(
            "roundtrip {name}.rs: fixpoint={} restored-exact={}",
            if fp { "ok" } else { "MISMATCH" },
            orig == restored
        );
    }
    println!("roundtrip: {total} files, fixpoint failures {fix_bad}, byte-exact restores {exact}/{total}");
    println!("checks: inline-guarantee failures {inline_bad}, unknown owners {owner_unknown}");
    // The gate is fixpoint + byte equality + the inline guarantee. Unknown
    // owners are reported but not fatal: the syn oracle cannot see items
    // that macros declare (docs/49 §7).
    let mut errs = Vec::new();
    if fix_bad > 0 {
        errs.push(format!("{fix_bad} fixpoint failure(s)"));
    }
    if exact < total {
        errs.push(format!("{} non-byte-exact restore(s)", total - exact));
    }
    if inline_bad > 0 {
        errs.push(format!("{inline_bad} inline-guarantee failure(s)"));
    }
    if !errs.is_empty() {
        return Err(errs.join(", ").into());
    }
    Ok(())
}
fn push_block_text(
    t: String,
    mode: i64,
    ind: usize,
    above: &mut Vec<AboveNote>,
    docs: &mut Vec<String>,
    intro: &mut Vec<String>,
) {
    if t.is_empty() && mode == 0 {
        return;
    }
    let pre = docs.is_empty();
    match mode {
        1 => intro.push(t),
        2 => docs.push(t),
        _ => above.push(AboveNote {
            text: t,
            detached: false,
            indent: ind,
            pre_docs: pre,
            pre_intro: false,
            sealed: false,
        }),
    }
}
pub(crate) fn comment_body(text: &str) -> String {
    if text.is_empty() {
        String::new()
    } else if text.starts_with('/') || text.starts_with(' ') {
        text.to_string()
    } else {
        format!(" {text}")
    }
}
