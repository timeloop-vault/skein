//! Room listings between linked daemons (#1113,
//! docs/skeind-p3b-design.md, "Listings" and "Peer-facing replies").
//!
//! `serve` is the owner side; `refresh` keeps the asker's cache and `clean`
//! checks what a peer replied.

pub(crate) mod clean;
pub(crate) mod limits;
pub(crate) mod refresh;
pub(crate) mod serve;

#[cfg(test)]
mod tests;
