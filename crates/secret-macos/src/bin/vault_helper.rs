//! Keeps a vault in a keychain file and opens it again, for the tests that run this program under
//! different signatures. It holds made-up values only.

#![cfg_attr(
    not(test),
    deny(
        clippy::string_slice,
        clippy::wildcard_enum_match_arm,
        clippy::cast_possible_truncation,
        clippy::cast_possible_wrap,
        clippy::cast_sign_loss
    )
)]

fn main() -> std::process::ExitCode {
    helper::main()
}

#[cfg(target_os = "macos")]
mod helper {
    use std::path::PathBuf;
    use std::process::ExitCode;
    use std::sync::Arc;
    use std::{fs, io};

    use security_framework::random::SecRandom;
    use yw_secret::model::{
        JournalKey, OutputKey, SecretName, SecretValue, VaultDocument, VaultId,
    };
    use yw_secret::ports::{Random, RandomUnavailable, Vault};
    use yw_secret_macos::{KeychainVault, PointerStore};

    /// Which build this is. A test writes another number over this one, for a program with other content.
    const BUILD: &str = "yw-secret-vault-helper build 0001";

    /// The name of the one secret.
    const SECRET: &str = "made-up";

    struct PointerFile(PathBuf);

    impl PointerStore for PointerFile {
        fn read(&self) -> io::Result<Option<String>> {
            match fs::read_to_string(&self.0) {
                Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
                name => name.map(Some),
            }
        }

        fn write(&self, name: &str) -> io::Result<()> {
            fs::write(&self.0, name)
        }
    }

    struct SystemRandom;

    impl Random for SystemRandom {
        fn fill(&self, bytes: &mut [u8]) -> Result<(), RandomUnavailable> {
            SecRandom::default()
                .copy_bytes(bytes)
                .map_err(|_| RandomUnavailable)
        }
    }

    pub fn main() -> ExitCode {
        match run(&std::env::args().skip(1).collect::<Vec<_>>()) {
            Ok(said) => {
                println!("{said}");
                ExitCode::SUCCESS
            }
            Err(why) => {
                eprintln!("{why}");
                ExitCode::FAILURE
            }
        }
    }

    fn run(arguments: &[String]) -> Result<String, Box<dyn std::error::Error>> {
        let [what, keychain, service, pointer, rest @ ..] = arguments else {
            return Ok(std::hint::black_box(BUILD).to_owned());
        };
        let vault = KeychainVault::new(
            keychain,
            service,
            Arc::new(PointerFile(pointer.into())),
            Arc::new(SystemRandom),
        )?;
        let name = SecretName::parse(SECRET)?;
        match (what.as_str(), rest) {
            ("keep", [value]) => {
                let document = VaultDocument::new(
                    VaultId::from_bytes([1; 16]),
                    JournalKey::from_bytes([2; 32]),
                    OutputKey::from_bytes([3; 32]),
                )
                .with_secret(
                    name,
                    SecretValue::parse(value)?,
                    OutputKey::from_bytes([4; 32]),
                );
                vault.replace(&document)?;
                Ok("kept".to_owned())
            }
            ("open", []) => {
                let document = vault.open()?;
                let value = document.value(&name).ok_or("the vault holds no such secret")?;
                Ok(format!("opened {}", value.expose()))
            }
            _ => Err("usage: keep <keychain> <service> <pointer> <value>, or open <keychain> <service> <pointer>".into()),
        }
    }
}

#[cfg(not(target_os = "macos"))]
mod helper {
    use std::process::ExitCode;

    pub fn main() -> ExitCode {
        eprintln!("this program needs macOS");
        ExitCode::FAILURE
    }
}
