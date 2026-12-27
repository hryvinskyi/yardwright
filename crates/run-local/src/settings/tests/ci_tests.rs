use yw_domain::commit::CommitSha;

use super::*;

#[test]
fn a_comment_for_an_accepted_commit_names_that_commit() {
    let settings = |ci: &str| parsed(&format!("[run.ci]\n{ci}\n{CHECK}"));
    let ci = settings("comment = \"/deploy {commit}\"\ntimeout = \"20m\"")
        .unwrap()
        .ci
        .unwrap();
    assert_eq!(ci.timeout, Duration::minutes(20));
    let head = CommitSha::parse("0123456789abcdef0123456789abcdef01234567").unwrap();
    assert_eq!(
        ci.comment.unwrap().on(&head),
        "/deploy 0123456789abcdef0123456789abcdef01234567"
    );
    for refused in [
        "comment = \"/deploy\"",
        "comment = \"/deploy {commit}\\nnow\"",
        "comment = \"/deploy {commit} {branch}\"",
        "timeout = \"0m\"",
        "required = [\" \"]",
        "bring_in_base = true",
    ] {
        assert!(
            matches!(settings(refused), Err(SettingsError::Ci(_))),
            "{refused}"
        );
    }
}

#[test]
fn a_wait_leaves_time_for_the_commit_made_with_the_base_too() {
    let once = "timeout = \"30m\"\nperson = [\"advisories\"]\n";
    for (options, minutes) in [
        (once.to_owned(), 30),
        (format!("{once}bring_in_base = true\n"), 60),
    ] {
        let settings = parsed(&format!("{CHECK}[run.ci]\n{options}")).unwrap();
        assert_eq!(
            settings.ci.unwrap().longest_wait(),
            Duration::minutes(minutes)
        );
    }
}
