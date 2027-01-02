//! The client against the real server router, served on an ephemeral port of this machine: every
//! call's typed answer, the refusals it maps, and the failures of a server that cannot be reached,
//! answers too slowly or answers something that is not yw.

#[cfg(test)]
mod support;

#[cfg(test)]
mod admin;
#[cfg(test)]
mod claim_passing;
#[cfg(test)]
mod documents;
#[cfg(test)]
mod failures;
#[cfg(test)]
mod items;
#[cfg(test)]
mod run_orders;
#[cfg(test)]
mod run_pictures;
#[cfg(test)]
mod run_words;
#[cfg(test)]
mod slots;
#[cfg(test)]
mod threads;
#[cfg(test)]
mod worktrees;
