//! Fault classes that hard.rs lacked when faults were planted (docs/49 §4.5).

/// A doc whose body has a rustdoc sub-heading.
///
/// ## Details
///
/// The line above must not be read as a ledger section header.
pub fn sub_heading() -> u32 {
    1
}

pub fn outdented() -> u32 {
  // a comment two columns left of its anchor (an `above-2` delta)
    let v = 2;
    v
}

pub fn colon_in_code() -> u32 {
    // text quoting inline code like `:elorw` and `x`: with a colon after it
    let w = 3;
    w
}

/// Doc lines with no space after the marker (regex-syntax `hir/mod.rs`):
///
///	let tabbed = 1;
///tight
pub fn no_space_docs() {}

pub struct Raw {
    /// A field whose name starts with `r` (once read as `everse`).
    pub reverse: bool,
    /// And a raw identifier.
    pub r#type: u8,
}

pub struct Lazy<T, F> {
    value: Option<T>,
    init: F,
}

impl<T, F: Fn() -> T> Lazy<T, F> {
    /// A method of an impl whose bounds hold `->` (once named `T::get`).
    pub fn get(&mut self) -> &T {
        if self.value.is_none() {
            self.value = Some((self.init)());
        }
        self.value.as_ref().unwrap()
    }
}

pub fn local_items() -> usize {
    /// First local constant.
    const MIN_LEN: usize = 2;
    /// Second local constant (once named `local_items::MIN_LEN::MAX_LEN`).
    const MAX_LEN: usize = 64;
    struct Finder;
    impl Finder {
        /// A method of a fn-local type.
        fn first(&self) -> usize {
            MIN_LEN
        }
        /// Its sibling (once chained under `first`).
        fn second(&self) -> usize {
            MAX_LEN
        }
    }
    Finder.first() + Finder.second()
}
