/*!
Block-form crate docs without a gutter.
*/

// leading plain comment
use std::fmt;

/** One-line block doc. */
pub fn one_line_block() {}

/**
Multi-line block doc without a gutter.
*/
pub fn multi_line_block() {}

pub enum E {
    /// Variant with an attribute line.
    #[allow(dead_code)]
    A,
    /// Plain variant.
    B,
}

/// Twin a (unix).
#[cfg(unix)]
pub fn a() {}
/// Twin a (other).
#[cfg(not(unix))]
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
