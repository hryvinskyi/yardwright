//! What a run does on its machine, with real processes.

#[cfg(test)]
#[cfg(unix)]
mod changes;
#[cfg(test)]
#[cfg(unix)]
mod checks;
#[cfg(test)]
#[cfg(unix)]
mod forge;
#[cfg(test)]
#[cfg(unix)]
mod launch;
#[cfg(test)]
#[cfg(unix)]
mod opened_trees;
#[cfg(all(test, unix))]
mod prepared_tree;
#[cfg(test)]
#[cfg(unix)]
mod publish;
#[cfg(test)]
#[cfg(unix)]
mod rounds;
#[cfg(test)]
#[cfg(unix)]
mod trees;
