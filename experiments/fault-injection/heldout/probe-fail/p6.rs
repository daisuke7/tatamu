use std::fmt;

#[cfg(unix)]
/// Twin a (unix).
pub fn a() {}
#[cfg(not(unix))]
/// Twin a (other).
pub fn a() {}
