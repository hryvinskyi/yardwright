//! The model refuses to start from a directory whose files are not the ones it was built for: every
//! file that is missing, cannot be read or holds other bytes than expected is named, so an operator
//! knows which one to fetch again.

#[cfg(test)]
mod refusals {
    use std::num::NonZeroUsize;

    use yw_embed_candle::{CandleEmbedder, FOR_ITEMS, FOR_NOTES, FileFault, LoadError};

    #[test]
    fn every_file_that_is_missing_unreadable_or_not_the_expected_one_is_named() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("tokenizer.json")).unwrap();
        std::fs::write(dir.path().join("model.safetensors"), b"not the weights").unwrap();

        let Err(error) = CandleEmbedder::load(FOR_ITEMS, dir.path(), NonZeroUsize::MIN) else {
            panic!("a directory without the model's files was accepted");
        };

        let LoadError::Files(faults) = &error else {
            panic!("refused for another reason: {error}");
        };
        assert!(
            matches!(
                faults.as_slice(),
                [
                    FileFault::Missing("config.json"),
                    FileFault::Unreadable {
                        file: "tokenizer.json",
                        ..
                    },
                    FileFault::Mismatch("model.safetensors"),
                ]
            ),
            "{faults:?}"
        );
        let message = error.to_string();
        for file in ["config.json", "tokenizer.json", "model.safetensors"] {
            assert!(message.contains(file), "{file} is not named in: {message}");
        }
    }

    #[test]
    fn the_configuration_says_which_of_the_models_the_other_files_must_be_of() {
        let dir = tempfile::tempdir().unwrap();
        let config = include_bytes!("files/granite-107m-config.json");
        std::fs::write(dir.path().join("config.json"), config).unwrap();
        let faults = |models| match CandleEmbedder::load(models, dir.path(), NonZeroUsize::MIN) {
            Err(LoadError::Files(faults)) => faults,
            Err(error) => panic!("refused for another reason: {error}"),
            Ok(_) => panic!("a directory without the model's files was accepted"),
        };

        let of_notes = faults(FOR_NOTES);
        assert!(
            matches!(
                of_notes.as_slice(),
                [
                    FileFault::Missing("tokenizer.json"),
                    FileFault::Missing("model.safetensors"),
                ]
            ),
            "{of_notes:?}"
        );
        let of_items = faults(FOR_ITEMS);
        assert!(
            matches!(of_items.first(), Some(FileFault::Mismatch("config.json"))),
            "{of_items:?}"
        );
    }
}
