//! Independent checks for the roundtrip gate (docs/49).
//!
//! `roundtrip` proves strip∘restore is an identity, but a fault that strip
//! and restore share (an owner named wrongly on both sides, a comment sent
//! to the ledger that should stay inline) is invisible to it. These checks
//! compare the pipeline's output against facts computed without it:
//!
//! * [`item_paths`]: every item path, enumerated with syn rather than with
//!   the line-based `owner_walk` that both the ledger and `owners` share.
//! * [`inline_counts`]: comments that the README's Guarantees say stay inline
//!   (SAFETY comments with their continuation lines, plain `/* */` blocks),
//!   counted in the original and in the stripped file.

use crate::comments::{blank_strings, find_line_comment};
use std::collections::HashSet;

/// Every item path that `owner_walk` could legitimately name, following its
/// conventions: `mod::Item`, `Type::method` for inherent and trait impls
/// (the self type's last segment), `Trait::item`, `Enum::Variant`,
/// `Enum::Variant::field`, `Struct::field`, `fn::Local` for fn-local items,
/// and `macro_rules!` names. `use` owners are not enumerated (callers skip
/// them). Returns `None` when the file does not parse.
pub fn item_paths(src: &str) -> Option<HashSet<String>> {
    let file = syn::parse_file(src).ok()?;
    let mut out = HashSet::new();
    walk_items(&file.items, "", &mut out);
    Some(out)
}

fn join(prefix: &str, name: &str) -> String {
    if prefix.is_empty() {
        name.to_string()
    } else {
        format!("{prefix}::{name}")
    }
}

fn type_tail(ty: &syn::Type) -> Option<String> {
    match ty {
        syn::Type::Path(p) => p.path.segments.last().map(|s| s.ident.to_string()),
        syn::Type::Reference(r) => type_tail(&r.elem),
        syn::Type::TraitObject(t) => t.bounds.iter().find_map(|b| match b {
            syn::TypeParamBound::Trait(tb) => {
                tb.path.segments.last().map(|s| s.ident.to_string())
            }
            _ => None,
        }),
        syn::Type::Paren(p) => type_tail(&p.elem),
        syn::Type::Group(g) => type_tail(&g.elem),
        _ => None,
    }
}

fn walk_fields(fields: &syn::Fields, prefix: &str, out: &mut HashSet<String>) {
    if let syn::Fields::Named(n) = fields {
        for f in &n.named {
            if let Some(id) = &f.ident {
                out.insert(join(prefix, &id.to_string().trim_start_matches("r#").to_string()));
            }
        }
    }
}

/// Items anywhere inside a body, nested blocks included (`if`, `match`
/// arms, closures), but not inside other items: `owner_walk` names all of
/// them under the item that owns the body.
fn walk_block(block: &syn::Block, prefix: &str, out: &mut HashSet<String>) {
    struct Collect(Vec<syn::Item>);
    impl<'ast> syn::visit::Visit<'ast> for Collect {
        fn visit_item(&mut self, i: &'ast syn::Item) {
            self.0.push(i.clone());
        }
    }
    let mut c = Collect(Vec::new());
    syn::visit::Visit::visit_block(&mut c, block);
    walk_items(&c.0, prefix, out);
}

fn walk_items(items: &[syn::Item], prefix: &str, out: &mut HashSet<String>) {
    for item in items {
        match item {
            syn::Item::Mod(m) => {
                let p = join(prefix, &m.ident.to_string());
                out.insert(p.clone());
                if let Some((_, inner)) = &m.content {
                    walk_items(inner, &p, out);
                }
            }
            syn::Item::Fn(f) => {
                let p = join(prefix, &f.sig.ident.to_string());
                out.insert(p.clone());
                walk_block(&f.block, &p, out);
            }
            syn::Item::Struct(s) => {
                let p = join(prefix, &s.ident.to_string());
                out.insert(p.clone());
                walk_fields(&s.fields, &p, out);
            }
            syn::Item::Union(u) => {
                let p = join(prefix, &u.ident.to_string());
                out.insert(p.clone());
                for f in &u.fields.named {
                    if let Some(id) = &f.ident {
                        out.insert(join(&p, &id.to_string()));
                    }
                }
            }
            syn::Item::Enum(e) => {
                let p = join(prefix, &e.ident.to_string());
                out.insert(p.clone());
                for v in &e.variants {
                    let vp = join(&p, &v.ident.to_string());
                    out.insert(vp.clone());
                    walk_fields(&v.fields, &vp, out);
                }
            }
            syn::Item::Trait(t) => {
                let p = join(prefix, &t.ident.to_string());
                out.insert(p.clone());
                for ti in &t.items {
                    let name = match ti {
                        syn::TraitItem::Fn(f) => {
                            if let Some(b) = &f.default {
                                walk_block(b, &join(&p, &f.sig.ident.to_string()), out);
                            }
                            Some(f.sig.ident.to_string())
                        }
                        syn::TraitItem::Const(c) => Some(c.ident.to_string()),
                        syn::TraitItem::Type(t) => Some(t.ident.to_string()),
                        _ => None,
                    };
                    if let Some(n) = name {
                        out.insert(join(&p, &n));
                    }
                }
            }
            syn::Item::Impl(i) => {
                let Some(ty) = type_tail(&i.self_ty) else { continue };
                let p = join(prefix, &ty);
                out.insert(p.clone());
                for ii in &i.items {
                    let name = match ii {
                        syn::ImplItem::Fn(f) => {
                            walk_block(&f.block, &join(&p, &f.sig.ident.to_string()), out);
                            Some(f.sig.ident.to_string())
                        }
                        syn::ImplItem::Const(c) => Some(c.ident.to_string()),
                        syn::ImplItem::Type(t) => Some(t.ident.to_string()),
                        _ => None,
                    };
                    if let Some(n) = name {
                        out.insert(join(&p, &n));
                    }
                }
            }
            syn::Item::Const(c) => {
                out.insert(join(prefix, &c.ident.to_string()));
            }
            syn::Item::Static(s) => {
                out.insert(join(prefix, &s.ident.to_string()));
            }
            syn::Item::Type(t) => {
                out.insert(join(prefix, &t.ident.to_string()));
            }
            syn::Item::Macro(m) => {
                if let Some(id) = &m.ident {
                    out.insert(join(prefix, &id.to_string()));
                }
            }
            _ => {}
        }
    }
}

/// (SAFETY comment lines incl. continuations, plain `/*` openers) in `src`,
/// counted the way the Guarantees state them: line comments whose text
/// starts with `SAFETY`, plus the `//` (non-doc) comment-only lines that
/// directly follow one; and block-comment openers that are not `/*!`/`/**`.
pub fn inline_counts(src: &str) -> (usize, usize) {
    let mut safety = 0;
    let mut plain = 0;
    let mut cont = false;
    for line in src.lines() {
        let t = line.trim();
        if cont && t.starts_with("//") && !t.starts_with("///") && !t.starts_with("//!") {
            safety += 1;
            continue;
        }
        cont = false;
        if let Some(pos) = find_line_comment(line) {
            let text = line[pos + 2..].trim_start();
            if !text.starts_with('/') && !text.starts_with('!') && text.starts_with("SAFETY") {
                safety += 1;
                cont = true;
            }
        }
        let blanked = blank_strings(line);
        let code_end = find_line_comment(line).unwrap_or(line.len());
        let mut from = 0;
        while let Some(rel) = blanked[from..code_end].find("/*") {
            let at = from + rel;
            let after = &line[at + 2..];
            let is_doc = after.starts_with('!') || (after.starts_with('*') && !after.starts_with("*/"));
            if !is_doc {
                plain += 1;
            }
            from = at + 2;
        }
    }
    (safety, plain)
}
