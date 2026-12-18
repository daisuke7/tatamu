use std::fmt;

pub enum E {
    /// Variant with attribute on the same line.
    #[allow(dead_code)] A,
    /// Plain variant.
    B,
}
