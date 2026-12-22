//! What the forge's checks say of a published commit.

/// Where one of the forge's checks on a commit stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CiStanding {
    /// It has not answered yet.
    Running,
    /// It accepts the commit.
    Passed,
    /// It has nothing to say of the commit.
    Skipped,
    /// It refuses the commit.
    Refused,
    /// It was cut off before it judged the commit, by a person or by the machine it ran on.
    Cancelled,
    /// It ended without judging the commit, and only a person can take it further.
    Interrupted,
}

/// One of the forge's checks on a commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CiCheck {
    /// Its name on the forge.
    pub name: String,
    /// Where it stands.
    pub standing: CiStanding,
}

/// What every check together says of the commit: the standing that decides.
///
/// The commit is accepted once a check has accepted it, none is against it and each of `required`
/// has accepted it. What skipped the commit did not judge it, so it is waited for as a check that
/// has yet to appear is: another workflow can still bring one. One that refuses decides only when
/// all have answered, so that the agent is told everything that is wrong at once. A refusal comes
/// before a check that was cut off: a forge cancels the checks beside one that failed. One that
/// waits for a person does too: to run the others again would not end that wait.
pub fn judge_ci(checks: &[CiCheck], required: &[String]) -> CiStanding {
    let any = |standing| checks.iter().any(|check| check.standing == standing);
    let accepted = |name: &String| {
        checks
            .iter()
            .any(|check| check.name == *name && check.standing == CiStanding::Passed)
    };
    if any(CiStanding::Running) {
        CiStanding::Running
    } else if any(CiStanding::Refused) {
        CiStanding::Refused
    } else if any(CiStanding::Interrupted) {
        CiStanding::Interrupted
    } else if any(CiStanding::Cancelled) {
        CiStanding::Cancelled
    } else if any(CiStanding::Passed) && required.iter().all(accepted) {
        CiStanding::Passed
    } else {
        CiStanding::Running
    }
}

/// Whether every check that refuses the commit is one of `person`, whose refusals a person settles.
pub fn refused_for_a_person(checks: &[CiCheck], person: &[String]) -> bool {
    let mut refusing = checks
        .iter()
        .filter(|check| check.standing == CiStanding::Refused)
        .peekable();
    refusing.peek().is_some() && refusing.all(|check| person.contains(&check.name))
}

/// Whether the refusal of the commit is over on the newest commit of its base, whose checks are
/// `base`: each check that refuses the commit accepts that one, and nothing under its name says
/// otherwise there.
pub fn mended_on_the_base(commit: &[CiCheck], base: &[CiCheck]) -> bool {
    commit
        .iter()
        .filter(|check| check.standing == CiStanding::Refused)
        .all(|refusing| {
            let mut there = base
                .iter()
                .filter(|check| check.name == refusing.name)
                .filter(|check| check.standing != CiStanding::Skipped)
                .peekable();
            there.peek().is_some() && there.all(|check| check.standing == CiStanding::Passed)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn checks(checks: &[(&str, CiStanding)]) -> Vec<CiCheck> {
        checks
            .iter()
            .map(|(name, standing)| CiCheck {
                name: (*name).to_owned(),
                standing: *standing,
            })
            .collect()
    }

    #[test]
    fn a_refusal_is_a_persons_only_when_no_other_check_refuses() {
        use CiStanding::{Passed, Refused};
        let person = ["advisories".to_owned()];
        let cases: [(&[(&str, CiStanding)], bool); 3] = [
            (&[("advisories", Refused), ("tests", Passed)], true),
            (&[("advisories", Refused), ("tests", Refused)], false),
            (&[("advisories", Passed), ("tests", Passed)], false),
        ];
        for (commit, expected) in cases {
            assert_eq!(
                refused_for_a_person(&checks(commit), &person),
                expected,
                "{commit:?}"
            );
        }
    }

    #[test]
    fn a_refusal_is_mended_only_where_the_base_shows_that_it_is() {
        use CiStanding::{Passed, Refused, Running, Skipped};
        let commit = checks(&[("advisories", Refused), ("tests", Passed)]);
        let cases: [(&[(&str, CiStanding)], bool); 7] = [
            (&[("advisories", Passed)], true),
            (&[("advisories", Passed), ("tests", Refused)], true),
            (&[("advisories", Skipped), ("advisories", Passed)], true),
            (&[("advisories", Refused), ("advisories", Passed)], false),
            (&[("advisories", Running)], false),
            (&[("advisories", Skipped)], false),
            (&[("tests", Passed)], false),
        ];
        for (base, expected) in cases {
            assert_eq!(
                mended_on_the_base(&commit, &checks(base)),
                expected,
                "{base:?}"
            );
        }
    }

    #[test]
    fn a_commit_is_accepted_only_when_every_check_it_needs_has_answered() {
        use CiStanding::{Cancelled, Interrupted, Passed, Refused, Running, Skipped};
        let cases: [(&[(&str, CiStanding)], CiStanding); 14] = [
            (&[], Running),
            (&[("lint", Passed)], Running),
            (&[("tests", Passed)], Passed),
            (&[("tests", Passed), ("lint", Running)], Running),
            (&[("tests", Refused), ("lint", Running)], Running),
            (&[("tests", Refused), ("lint", Interrupted)], Refused),
            (&[("tests", Passed), ("lint", Interrupted)], Interrupted),
            (&[("tests", Refused), ("lint", Cancelled)], Refused),
            (&[("tests", Cancelled), ("lint", Interrupted)], Interrupted),
            (&[("tests", Passed), ("lint", Cancelled)], Cancelled),
            (&[("lint", Refused)], Refused),
            (&[("tests", Passed), ("lint", Skipped)], Passed),
            (&[("tests", Skipped), ("lint", Passed)], Running),
            (&[("tests", Skipped), ("tests", Passed)], Passed),
        ];
        for (checks, expected) in cases {
            let standing: Vec<CiCheck> = checks
                .iter()
                .map(|(name, standing)| CiCheck {
                    name: (*name).to_owned(),
                    standing: *standing,
                })
                .collect();
            assert_eq!(
                judge_ci(&standing, &["tests".to_owned()]),
                expected,
                "{checks:?}"
            );
        }
        let skipped = CiCheck {
            name: "greeting".to_owned(),
            standing: Skipped,
        };
        assert_eq!(judge_ci(&[skipped], &[]), Running, "nobody judged it yet");
    }
}
