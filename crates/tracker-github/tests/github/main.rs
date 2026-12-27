//! The GitHub adapter against a stand-in for GitHub on the loopback address: whom a token signs in
//! as, how each failure is answered, the issues and comments it opens, finds and closes, the board
//! rows it writes and reads, the reads of the ingest and the forge, and that no token reaches what
//! it returns.

#[cfg(test)]
mod board;
#[cfg(test)]
mod failures;
#[cfg(test)]
mod forge;
#[cfg(test)]
mod identity;
#[cfg(test)]
mod issues;
#[cfg(test)]
mod reads;
#[cfg(test)]
mod secrets;
#[cfg(test)]
mod support;
#[cfg(test)]
mod talks;
