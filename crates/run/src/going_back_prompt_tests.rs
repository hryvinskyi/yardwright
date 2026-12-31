//! What an agent is told once the run went back to an earlier turn.

use super::*;

const AGAIN: &str = "are again as they were after your last answer";
const CHANGED: &str = "were changed after your last answer";
const MORE: &str = "hold work that is not told of here";
const BEGUN: &str = "Another agent worked on this item before you";

/// What the agent of `run` is told by a machine whose last account of the change is of a later turn.
fn told_after(run: &Run) -> String {
    let State::Implementing(assignment) = *run.state() else {
        panic!("{:?}", run.state());
    };
    let given = run.given();
    let given = Given {
        handing_over: given.handing_over.map(|before| HandingOver {
            account: LastAccount {
                reply: "The last account.",
                ..LastAccount::default()
            },
            ..before
        }),
        ..given
    };
    implementer_prompt(&item(), assignment, &[], given)
}

/// Asserts that `prompt` holds each of `has` once, and in this order, and none of `lacks`.
fn holds(prompt: &str, has: &[&str], lacks: &[&str]) {
    let mut rest = prompt;
    for text in has {
        assert_eq!(prompt.matches(text).count(), 1, "{text}: {prompt}");
        rest = rest
            .split_once(text)
            .unwrap_or_else(|| panic!("{text} comes too early: {prompt}"))
            .1;
    }
    for text in lacks {
        assert!(!prompt.contains(text), "{text}: {prompt}");
    }
}

#[test]
fn an_agent_is_told_the_talk_up_to_where_the_run_went_back_to_and_how_the_files_are() {
    let question = "Is a refund of zero charged a fee?";
    let last = "The last account.";
    let later = ["\nw-3\n", question, "This was turn 3.", last];
    let with = |more: &[&'static str]| [&later[..], more].concat();

    let anew = |files| told_after(&back(three_turns(), "w-4", after(2), files));
    let heard = ["\nw-1\n", "\nw-2\n", "This was turn 2.", NEXT];
    let same = [AGAIN, CHANGED];
    holds(
        &anew(true),
        &[&[BEGUN][..], &heard].concat(),
        &with(&[&same[..], &[MORE]].concat()),
    );
    holds(
        &anew(false),
        &[&[BEGUN, MORE][..], &heard].concat(),
        &with(&same),
    );

    // The turns after the third are of another session.
    let four = || worked(three_turns(), 2, [says_key("w-5"), Step::Implemented]);
    let same = |files| told_after(&back(four(), "w-6", after(3), files));
    let known = [
        "\nw-1\n",
        "\nw-5\n",
        question,
        "This was turn 3.",
        last,
        BEGUN,
        MORE,
    ];
    holds(
        &same(true),
        &[AGAIN, NEXT],
        &[&known[..], &[CHANGED]].concat(),
    );
    holds(
        &same(false),
        &[CHANGED, NEXT],
        &[&known[..], &[AGAIN]].concat(),
    );
}

#[test]
fn files_are_called_what_they_were_only_until_somebody_changes_them() {
    let went = || back(on_the_forge(), "w-4", after(3), true);
    holds(&told_after(&went()), &[AGAIN], &[CHANGED]);
    let up = |brings| [Step::Stopped, taken_up_for(None, brings)];
    for since in [
        vec![Step::CutOff],
        [&up(None)[..], &[prepared()]].concat(),
        [&up(Some(base()))[..], &[Step::BroughtIn]].concat(),
        [&up(Some(base()))[..], &[conflicts()]].concat(),
    ] {
        holds(&told_after(&walk(went(), since)), &[CHANGED], &[AGAIN]);
    }
    let answered = worked(went(), 1, [Step::Implemented, says_key("w-5")]);
    holds(&told_after(&answered), &["\nw-5\n"], &[AGAIN, CHANGED]);
}

#[test]
fn a_session_that_begins_long_after_a_return_is_told_of_work_that_its_talk_left() {
    let went = |files| {
        let run = back(three_turns(), "w-4", after(2), files);
        let mut run = worked(run, 2, [Step::Implemented, says_key("w-5")]);
        run.wish_is_done(GoesOnIn::NewSession);
        told_after(&run)
    };
    let heard = ["\nw-1\n", "\nw-2\n", "The last account.", "\nw-5\n"];
    holds(&went(false), &[&[MORE][..], &heard].concat(), &["\nw-3\n"]);
    holds(&went(true), &heard, &[MORE, "\nw-3\n"]);
}

#[test]
fn an_answer_the_run_went_back_to_is_told_once_and_not_as_one_that_nobody_read() {
    let run = new_run(limits(Duration::HOUR, 1, None)).following(Pipeline::plan_first().clone());
    let run = worked(run, 1, [prepared(), explained(PLAN)]);
    let nobody = "nobody read";
    let same = back(walk(run.clone(), [says("Approve")]), "w-1", after(1), true);
    let whole = "give the whole answer anew";
    holds(
        &told_after(&same),
        &[AGAIN, NEXT, whole],
        &[nobody, "agreed to"],
    );

    let steps = [says("Approve"), Step::Implemented];
    let anew = back(worked(run, 1, steps), "w-1", after(1), true);
    let lacks = [nobody, "agreed to", "This was turn 1.", "The last account."];
    holds(&told_after(&anew), &[BEGUN, PLAN, NEXT, whole], &lacks);
}

#[test]
fn two_thousand_characters_are_kept_of_what_an_agent_answered_and_a_cut_shows() {
    let kept = |account: &str| {
        let of_a_turn = Worked {
            session: session(1),
            from: commit(0),
            to: commit(1),
            account: account.to_owned(),
            at: moment(1),
        };
        let run = roomy([prepared()]);
        let run = run.after_agent(Step::Implemented, Spent::default(), of_a_turn);
        run.unwrap().account_at(after(1)).unwrap().to_owned()
    };
    let full = "é".repeat(2000);
    assert_eq!(kept(&full), full);
    let cut = format!("{}…", "é".repeat(1999));
    assert_eq!(kept(&format!("{full}é")), cut);
}
