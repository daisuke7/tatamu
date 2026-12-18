// Doc and attribute forms outside the measured corpora (docs/49 §13.3):
// ` * ` gutters, a doc block sharing its line with code, an attribute
// and a variant on one line, attributes above docs, multi-line impl
// generics. Each one failed byte-exact restore or naming before §14.

/*!
 * Block-form crate docs.
 */

// leading plain comment
use std::fmt;

/** One-line block doc. */
pub fn one_line_block() {}

/**
 * Multi-line block doc.
 */
pub fn multi_line_block() {}

/** Block doc with trailing text */ pub fn block_then_code() {}

pub enum E {
    /// Variant with attribute on the same line.
    #[allow(dead_code)] A,
    /// Plain variant.
    B,
}

#[cfg(unix)]
/// Twin a (unix).
pub fn a() {}
#[cfg(not(unix))]
/// Twin a (other).
pub fn a() {}

pub fn tight() -> u32 {
    let x = 1;// zero-gap tail comment
    let y = vec![1, 2]
        .iter()
        // comment inside a method chain
        .map(|v| v + 1)
        .sum::<u32>();
    let z = [x
        // comment inside brackets
        ]
        [0];
    x + y + z
}

impl<
    T: fmt::Debug,
> fmt::Display for Wrap<T> {
    /// Method of an impl whose generics span lines.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}", self.0)
    }
}

pub struct Wrap<T>(pub T);

pub trait Tr
{
    /// Method of a trait whose brace is on the next line.
    fn m(&self);
}
