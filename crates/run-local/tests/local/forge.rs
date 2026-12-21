//! The local process boundary of the REST forge.

use std::fs;
use std::os::unix::fs::PermissionsExt as _;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use yw_domain::review::PrRef;
use yw_run::{Forge, ForgeError, PrState};
use yw_run_local::GhForge;

struct Fake {
    directory: tempfile::TempDir,
    program: PathBuf,
}

impl Fake {
    fn new(script: &str) -> Self {
        let directory = tempfile::tempdir().unwrap();
        let program = directory.path().join("gh");
        fs::write(&program, format!(
            "#!/bin/sh\nprintf '%s\\n' \"$*\" >> calls\ncase \"$1 $2 $3\" in 'api --method GET') ;; *) exit 2 ;; esac\n{script}"
        )).unwrap();
        let mut permissions = fs::metadata(&program).unwrap().permissions();
        permissions.set_mode(0o700);
        fs::set_permissions(&program, permissions).unwrap();
        Self { directory, program }
    }

    fn forge(&self) -> GhForge {
        GhForge::new(&self.program, self.directory.path())
    }

    fn state(&self) -> Result<PrState, ForgeError> {
        self.forge().state(&PrRef::parse("acme/widgets#7").unwrap())
    }

    fn calls(&self) -> Vec<String> {
        fs::read_to_string(self.directory.path().join("calls"))
            .unwrap()
            .lines()
            .map(str::to_owned)
            .collect()
    }
}

const OPEN: &str = r#"printf 'HTTP/2.0 200 OK\r\n\r\n{"number":7,"state":"open","merged_at":null,"base":{"ref":"main","repo":{"full_name":"acme/widgets"}},"head":{"ref":"work","repo":{"full_name":"acme/widgets"}}}'"#;

#[test]
fn polling_reads_both_large_streams_and_returns_the_rest_state() {
    let fake = Fake::new(&format!(
        r#"ulimit -t 2
        dd if=/dev/zero bs=1024 count=100 2>/dev/null | tr '\000' ' ' >&2
        {OPEN}
        dd if=/dev/zero bs=1024 count=150 2>/dev/null | tr '\000' ' '
        "#,
    ));
    assert_eq!(fake.state().unwrap(), PrState::Open);
    assert!(fake.calls()[0].contains("repos/acme/widgets/pulls/7"));
}

#[test]
fn polling_retries_a_transient_response_within_its_budget() {
    let fake = Fake::new(&format!(
        r#"
        if [ ! -f tried ]; then
            touch tried
            printf 'HTTP/2.0 503 Service Unavailable\r\nRetry-After: 0\r\n\r\n{{}}'
            exit 1
        fi
        {OPEN}
    "#
    ));
    assert_eq!(fake.state().unwrap(), PrState::Open);
    assert_eq!(fake.calls().len(), 2);
}

#[test]
fn polling_stops_with_retry_advice_when_rate_limited_beyond_its_budget() {
    let fake = Fake::new(
        "printf 'HTTP/2.0 429 Too Many Requests\\r\\nRetry-After: 3600\\r\\n\\r\\n{}'; exit 1",
    );
    let started = Instant::now();
    let error = fake.state().unwrap_err().to_string();
    assert!(error.contains("retry") && error.contains("3600"), "{error}");
    assert_eq!(fake.calls().len(), 1);
    assert!(started.elapsed() < Duration::from_secs(10));
}

#[test]
fn invalid_or_oversized_replies_keep_both_streams_out_of_errors() {
    for invalid in [
        "printf 'private-response'; printf 'private-stderr' >&2",
        "printf 'private-response'; dd if=/dev/zero bs=1024 count=9000 2>/dev/null",
    ] {
        let fake = Fake::new(&format!("printf 'HTTP/2.0 200 OK\\r\\n\\r\\n'; {invalid}"));
        let error = fake.state().unwrap_err();
        assert!(matches!(error, ForgeError::Unreadable { .. }), "{error:?}");
        assert!(!format!("{error:?}").contains("private-"), "{error:?}");
        assert_eq!(fake.calls().len(), 1);
    }
}
