//! The digest that a snapshot is known by.

use super::SnapshotInputs;
use crate::digest::{Digest, Digester};

impl SnapshotInputs {
    /// The identity of the snapshot: another one as soon as any of the inputs is another.
    pub fn identity(&self) -> Digest {
        let Self {
            repository,
            revision,
            build,
            selection,
            facts,
            grammars,
            artifacts,
            adapters,
            resolver,
            files,
            packages,
            interfaces,
            evidence,
        } = self;
        let mut digester = Digester::new();
        digester
            .part(repository.as_str().as_bytes())
            .part(revision.as_str().as_bytes())
            // A build has a name, so the empty one stands for none.
            .part(build.as_ref().map_or("", |build| build.as_str()).as_bytes())
            .number(selection.0.into())
            .number(facts.0.into())
            .number(resolver.0.into());
        map(
            &mut digester,
            grammars
                .iter()
                .map(|(language, version)| (language.as_str(), version.0.as_bytes())),
        );
        map(
            &mut digester,
            artifacts
                .iter()
                .map(|(build, artifact)| (build.as_str(), &artifact.as_bytes()[..])),
        );
        map(
            &mut digester,
            adapters
                .iter()
                .map(|(adapter, version)| (adapter.as_str(), version.as_bytes())),
        );
        for digest in [files, packages, interfaces, evidence] {
            digester.part(digest.as_bytes());
        }
        digester.finish()
    }
}

/// Adds the entries of a map with their number, so that they are told from those of the next one.
fn map<'a>(digester: &mut Digester, entries: impl ExactSizeIterator<Item = (&'a str, &'a [u8])>) {
    digester.number(u64::try_from(entries.len()).unwrap_or(u64::MAX));
    for (key, value) in entries {
        digester.part(key.as_bytes()).part(value);
    }
}
