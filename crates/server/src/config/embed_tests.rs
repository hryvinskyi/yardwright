use std::collections::HashMap;
use std::num::NonZeroUsize;
use std::path::PathBuf;

use super::{Config, ConfigError, EmbedConfig};

fn parse(pairs: &[(&str, &str)]) -> Result<Config, ConfigError> {
    let map: HashMap<String, String> = pairs
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect();
    Config::from_lookup(|var| map.get(var).cloned())
}

#[test]
fn a_model_directory_turns_matching_by_meaning_on_and_its_absence_leaves_it_off() {
    let on = parse(&[
        ("YW_DATABASE", "yw.db"),
        ("YW_EMBED_MODEL_DIR", " /models/bge "),
    ])
    .unwrap();
    assert_eq!(
        on.embed,
        Some(EmbedConfig {
            dir: PathBuf::from("/models/bge"),
            threads: None,
        })
    );
    let off = parse(&[("YW_DATABASE", "yw.db")]).unwrap();
    assert_eq!(off.embed, None);
}

#[test]
fn the_models_threads_are_a_whole_number_of_at_least_one() {
    let config = parse(&[
        ("YW_DATABASE", "yw.db"),
        ("YW_EMBED_MODEL_DIR", "/models/bge"),
        ("YW_EMBED_THREADS", "1"),
    ])
    .unwrap();
    assert_eq!(
        config.embed.and_then(|embed| embed.threads),
        Some(NonZeroUsize::MIN)
    );
    let error = parse(&[
        ("YW_DATABASE", "yw.db"),
        ("YW_EMBED_MODEL_DIR", "/models/bge"),
        ("YW_EMBED_THREADS", "0"),
    ])
    .unwrap_err();
    assert!(error.to_string().starts_with("YW_EMBED_THREADS"), "{error}");
}

#[test]
fn the_threads_are_of_either_model_and_refused_without_one() {
    let notes = parse(&[
        ("YW_DATABASE", "yw.db"),
        ("YW_KNOWLEDGE_MODEL_DIR", "/models/notes"),
        ("YW_EMBED_THREADS", "2"),
    ])
    .unwrap();
    assert_eq!(notes.embed, None);
    assert_eq!(
        notes.knowledge_model,
        Some(EmbedConfig {
            dir: PathBuf::from("/models/notes"),
            threads: NonZeroUsize::new(2),
        })
    );
    let error = parse(&[("YW_DATABASE", "yw.db"), ("YW_EMBED_THREADS", "2")]).unwrap_err();
    assert!(
        error.to_string().starts_with("YW_EMBED_MODEL_DIR"),
        "{error}"
    );
}
