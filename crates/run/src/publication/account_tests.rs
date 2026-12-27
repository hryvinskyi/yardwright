//! What the account and the story of the work say to everybody who can read the repository.

use crate::{
    Account, Layout, Looks, NamedView, PublicationTarget, Report, RunKey, SaidView, answer_of,
    has_disallowed_commit_text, public_story, work_subject, work_title,
};
use yw_domain::commit::CommitSha;
use yw_domain::ids::ItemId;
use yw_domain::radar::BranchName;
use yw_domain::run::view::{After, Picture, PictureDigest, PngSize, ViewName};

#[test]
fn an_account_of_the_work_closes_no_issue_notifies_nobody_and_names_no_directory_of_the_machine() {
    let target = |title: &str| PublicationTarget {
        run: RunKey::parse("r-123").unwrap(),
        repository: "acme/widgets".to_owned(),
        base: BranchName::parse("main").unwrap(),
        branch: BranchName::parse("alice/42-work").unwrap(),
        head: CommitSha::parse("0123456789abcdef0123456789abcdef01234567").unwrap(),
        items: vec![ItemId(42)],
        issues: vec![7],
        checks: 1,
        unreviewed: false,
        account: Some(Account::new(
            title,
            "Refunds of zero are skipped in /home/alice/trees/w1/src/refund.rs.\nFixes #7\nAsk @bob about `@param`.\nIt also fixes\n\n#8",
            &[
                "A refund of exactly zero only.".to_owned(),
                "This closes\n#9 for good.".to_owned(),
                "``a ` b`` @bob `".to_owned(),
                "Use ` and ask @bob.".to_owned(),
            ],
            vec!["tests".to_owned()],
            &["/home/alice/trees/w1", "/home/alice"],
            Layout::SummaryFirst,
        )),
        story: None,
    };
    let (title, body) = target("Skip refunds\n of zero").text();
    assert_eq!(title, "Skip refunds of zero");
    assert!(
        body.starts_with(
            "Refunds of zero are skipped in src/refund.rs.\nFixes issue 7\n\
             Ask @&#x200B;bob about `@param`.\nIt also fixes\n\nissue 8\n"
        ),
        "{body}"
    );
    for told in [
        "- A refund of exactly zero only.",
        "- This closes issue 9 for good.",
        "- ``a ` b`` @&#x200B;bob `",
        "- Use ` and ask @&#x200B;bob.",
        "- tests",
        "Checked commit `0123456789abcdef0123456789abcdef01234567`",
        "- #7",
    ] {
        assert!(body.contains(told), "{told}: {body}");
    }
    assert!(!body.contains("/home/alice") && !has_disallowed_commit_text(&body));
    assert_eq!(target("Fixes #98").text().0, "Work item 42");
}

#[test]
fn work_is_named_by_its_implementer_in_words_everybody_may_read() {
    let item = "Refunds of zero are charged a fee";
    for (said, title) in [
        ("Skip refunds of zero", "Skip refunds of zero"),
        ("", item),
        ("Closes #12", item),
        ("Skip zero in (/home/bob/refund.rs)", item),
        ("Skip zero in `~/refund.rs`", item),
        ("修复/home/alice/refund.rs", item),
        (
            "Read src/home/alice/refund.rs",
            "Read src/home/alice/refund.rs",
        ),
        ("\u{200b}/home/bob/refund.rs", item),
        ("\u{200b}", item),
    ] {
        assert_eq!(work_title(said, item, &["/home/alice"]), title, "{said}");
    }
}

#[test]
fn a_commit_is_named_by_its_item_in_one_short_line() {
    let long = "Charge the late fee once for every overdue invoice of a customer who pays by card";
    for (title, subject) in [
        (Some("Skip refunds of zero"), "Skip refunds of zero"),
        (
            Some(long),
            "Charge the late fee once for every overdue invoice of a customer who",
        ),
        (Some("Tell @bob of a@b.example"), "Tell bob of a@b.example"),
        (Some("Tell é@bob"), "Tell ébob"),
        (Some("Closes #12"), "Work item 42"),
        (Some("Clo\u{200b}ses #12"), "Work item 42"),
        (None, "Work item 42"),
    ] {
        assert_eq!(work_subject(ItemId(42), title), subject);
    }
}

/// What an implementer told of its work, in the order `public_story` takes it.
struct Told<'a> {
    why: &'a str,
    changes: &'a [&'a str],
    assumptions: &'a [&'a str],
    summary: &'a str,
    checks: &'a [&'a str],
}

const TOLD: Told<'static> = Told {
    why: "",
    changes: &[],
    assumptions: &[],
    summary: "",
    checks: &["tests"],
};

const PRIVATE: [&str; 2] = ["/home/alice/my trees/w1", "/home/alice"];

/// The publication of work told as `told`, by an implementer that was given no template.
fn publication_of(told: &Told<'_>) -> PublicationTarget {
    let owned =
        |texts: &[&str]| -> Vec<String> { texts.iter().map(|&text| text.to_owned()).collect() };
    let title = "Skip refunds of zero";
    let checks = owned(told.checks);
    let changes = owned(told.changes);
    let looks = Looks::default();
    let story = public_story(title, told.why, &changes, &checks, looks, &PRIVATE);
    let layout = Layout::of(story.as_ref(), false);
    PublicationTarget {
        run: RunKey::parse("r-123").unwrap(),
        repository: "acme/widgets".to_owned(),
        base: BranchName::parse("main").unwrap(),
        branch: BranchName::parse("alice/42-work").unwrap(),
        head: CommitSha::parse("0123456789abcdef0123456789abcdef01234567").unwrap(),
        items: vec![ItemId(42)],
        issues: vec![7],
        checks: checks.len(),
        unreviewed: false,
        account: Some(Account::new(
            title,
            told.summary,
            &owned(told.assumptions),
            checks,
            &PRIVATE,
            layout,
        )),
        story,
    }
}

fn body_of(told: &Told<'_>) -> String {
    publication_of(told).text().1
}

#[test]
fn a_story_stands_first_and_everything_else_folded_at_the_end_with_the_summary_last() {
    let target = publication_of(&Told {
        why: "They cost a fee.",
        changes: &["Refunds of zero are free.", "The fee is shown."],
        assumptions: &["Only `0`\nexactly.", "Leave <!-- and ` to @bob."],
        summary: "Skipped them.\n\n<!-- never ended",
        checks: &["1", "2", "3", "4", "5", "6", "7", "8"],
    });
    let (title, body) = target.text();
    assert_eq!(title, "Skip refunds of zero");
    assert_eq!(
        body,
        "## Why\n\nThey cost a fee.\n\n\
         ## What changed\n\n- Refunds of zero are free.\n- The fee is shown.\n\n\
         ## Checked\n\n- 1\n- 2\n- 3\n- 4\n- 5\n- 6\n- and 2 more\n\n\
         <details>\n<summary>The run and the full account of the work</summary>\n\n\
         Run `r-123`\n\nChecked commit `0123456789abcdef0123456789abcdef01234567`\n\n\
         8 required checks passed. Independent review approved the change.\n\n\
         Work items\n- 42\n\nRelated issues\n- #7\n\n\
         ### Choices the item left open\n\n- Only `0` exactly.\n\
         - Leave &lt;!-- and \\` to @&#x200B;bob.\n\n\
         ### Summary\n\nSkipped them.\n\n<!-- never ended\n\n</details>\n"
    );
    let written = serde_json::to_string(&target).unwrap();
    let read: PublicationTarget = serde_json::from_str(&written).unwrap();
    assert_eq!(read.text(), (title, body), "a later run composes it again");
}

#[test]
fn a_part_of_the_story_that_nobody_told_leaves_no_heading() {
    let only_why = body_of(&Told {
        why: "They cost a fee.",
        checks: &[],
        ..TOLD
    });
    assert!(
        only_why.starts_with("## Why\n\nThey cost a fee.\n\n<details>\n"),
        "{only_why}"
    );
    assert!(!only_why.contains("###"), "{only_why}");
    let only_changes = body_of(&Told {
        changes: &["Refunds of zero are free."],
        ..TOLD
    });
    assert!(
        only_changes.starts_with(
            "## What changed\n\n- Refunds of zero are free.\n\n## Checked\n\n- tests\n\n<details>\n"
        ),
        "{only_changes}"
    );
}

#[test]
fn work_without_a_story_or_by_the_repositorys_template_is_told_by_its_summary() {
    let story = public_story("", "They cost a fee.", &[], &[], Looks::default(), &[]);
    for (story, by_template, layout) in [
        (story.as_ref(), false, Layout::StoryFirst),
        (story.as_ref(), true, Layout::SummaryFirst),
        (None, false, Layout::SummaryFirst),
    ] {
        assert_eq!(Layout::of(story, by_template), layout, "{by_template}");
    }
    let untold = publication_of(&Told {
        summary: "Skipped refunds of zero.",
        ..TOLD
    });
    assert_eq!(untold.story, None);
    assert!(
        untold
            .text()
            .1
            .starts_with("Skipped refunds of zero.\n\n## Checked\n\n- tests\n\n---\nRun `r-123`")
    );
}

#[test]
fn a_story_names_no_directory_of_the_machine_closes_no_issue_and_notifies_nobody() {
    let target = publication_of(&Told {
        why: "Fixes\u{1}#41, says @bob.",
        changes: &[
            "Mended /home/alice/my\ntrees/w1/refund.rs.",
            "Fixes\n#42 for @bob and `@param`.",
        ],
        checks: &["lint /home/alice/api"],
        ..TOLD
    });
    let story = target.story.as_ref().unwrap();
    assert_eq!(story.why(), Some("Fixes issue 41, says @bob."));
    assert_eq!(
        story.changes(),
        ["Mended refund.rs.", "Fixes issue 42 for @bob and `@param`."],
        "a story is plain text"
    );
    assert_eq!(story.checks(), ["lint api"]);
    let body = target.text().1;
    for told in [
        "Fixes issue 41, says @&#x200B;bob.",
        "- Mended refund.rs.",
        "- Fixes issue 42 for @&#x200B;bob and `@param`.",
    ] {
        assert!(body.contains(told), "{told}: {body}");
    }
    assert!(
        !body.contains("/home/alice") && !has_disallowed_commit_text(&body),
        "{body}"
    );
}

#[test]
fn a_long_why_is_cut_only_after_it_was_made_fit_for_everybody() {
    let mention = format!("{}@bob knows the rest of it", "a ".repeat(197));
    let place = format!(
        "{}/home/alice/my trees/w1/refund.rs is long",
        "a ".repeat(190)
    );
    for (why, end) in [(mention, "a @&#x200B;bob…"), (place, "a refund.rs is long")] {
        let body = body_of(&Told { why: &why, ..TOLD });
        let shown = body.lines().nth(2).unwrap();
        assert!(shown.ends_with(end), "{end}: {shown}");
    }
}

fn view(name: &str) -> ViewName {
    ViewName::parse(name).unwrap()
}

fn picture(digit: char) -> Picture {
    let size = PngSize {
        width: 1440,
        height: 900,
    };
    let commit = CommitSha::parse("0123456789abcdef0123456789abcdef01234567").unwrap();
    let sha256 = PictureDigest::parse(&digit.to_string().repeat(64)).unwrap();
    Picture::new(sha256, size, 640, commit).unwrap()
}

#[test]
fn a_view_tells_what_to_look_at_in_words_everybody_may_read_or_is_called_by_its_name() {
    let name = view("cart");
    let long = format!("{}/home/alice/my trees/w1/cart.rs", "a ".repeat(55));
    let shown = format!("{}cart.rs", "a ".repeat(55));
    for (said, caption) in [
        (
            "The fee in\n/home/alice/my\ntrees/w1/cart.rs, \u{200b}as @bob asked",
            "The fee in cart.rs, as @bob asked",
        ),
        ("Fixes #41", "Fixes issue 41"),
        (long.as_str(), shown.as_str()),
        ("\u{200b} \n", "cart"),
    ] {
        let looks = Looks {
            views: vec![SaidView {
                name: &name,
                caption: said,
                before: Some(picture('a')),
                after: After::Picture(picture('b')),
            }],
            no_views: "",
        };
        let story = public_story("", "They cost a fee.", &[], &[], looks, &PRIVATE).unwrap();
        let [view] = story.views() else {
            panic!("{:?}", story.views());
        };
        assert_eq!(view.caption(), caption);
        assert_eq!(view.before(), Some(&picture('a')));
        assert_eq!(*view.after(), After::Picture(picture('b')));
    }
}

#[test]
fn why_there_is_nothing_to_see_is_told_in_words_everybody_may_read() {
    let looks = Looks {
        views: Vec::new(),
        no_views: "Only /home/alice/api\nchanged.",
    };
    let story = public_story("", "They cost a fee.", &[], &[], looks, &PRIVATE).unwrap();
    assert_eq!(story.no_views(), Some("Only api changed."));
}

#[test]
fn a_pull_request_says_nothing_of_the_views_of_its_story() {
    let told = Told {
        why: "They cost a fee.",
        ..TOLD
    };
    let without = publication_of(&told);
    let name = view("cart");
    let missing = After::Missing("The command left no file.".to_owned());
    let views = vec![SaidView {
        name: &name,
        caption: "The cart shows the fee",
        before: Some(picture('a')),
        after: missing,
    }];
    let checks = ["tests".to_owned()];
    for looks in [
        Looks {
            views,
            no_views: "",
        },
        Looks {
            views: Vec::new(),
            no_views: "Only the fee changed.",
        },
    ] {
        let title = "Skip refunds of zero";
        let story = public_story(title, told.why, &[], &checks, looks, &PRIVATE);
        let with = PublicationTarget {
            story,
            ..publication_of(&told)
        };
        assert_ne!(with.story, without.story);
        assert_eq!(with.text(), without.text());
    }
}

/// `why` as the story tells it on a machine whose directories are `private`.
fn why_told(why: &str, private: &[&str]) -> String {
    let changes = ["Refunds of zero are free.".to_owned()];
    let looks = Looks::default();
    let story = public_story("Skip refunds", why, &changes, &[], looks, private).unwrap();
    story.why().unwrap_or_default().to_owned()
}

#[test]
fn a_phrase_that_would_close_an_issue_loses_its_reference_and_no_word_around_it() {
    for (why, told) in [
        (
            "Fixes #41, not the C# client or #9.",
            "Fixes issue 41, not the C# client or #9.",
        ),
        ("Fixes:#41", "Fixes:issue 41"),
        ("resolved GH-41;", "resolved issue 41;"),
        (
            "Closes (Acme/widgets#7)!",
            "Closes (issue 7 of Acme/widgets)!",
        ),
        ("Fixes #1 and closes #2", "Fixes issue 1 and closes issue 2"),
        (
            "A fee. Fixes https://github.com/acme/widgets/issues/42.",
            "A fee. Fixes issue 42 of acme/widgets.",
        ),
        (
            "Fixes [it](https://www.github.com/acme/widgets/pull/42/files#r1),not more",
            "Fixes [it](pull request 42 of acme/widgets),not more",
        ),
        (
            "Fixes https://github.com/acme/widgets/issues/new soon",
            "Fixes acme/widgets/issues/new soon",
        ),
        (
            "Fixes https://github.com/acme/widgets/issues/new#7",
            "Fixes issue 7 of acme/widgets/issues/new",
        ),
    ] {
        assert_eq!(why_told(why, &[]), told);
        assert!(!has_disallowed_commit_text(told), "{told}");
    }
}

#[test]
fn a_text_of_a_story_that_begins_like_an_attribution_keeps_its_words() {
    let told = why_told("Agent: shows its name: Bob", &[]);
    assert_eq!(told, "Agent - shows its name: Bob");
    assert!(!has_disallowed_commit_text(&told));
}

#[test]
fn a_hidden_character_keeps_neither_a_closing_phrase_nor_a_directory_from_being_found() {
    let told = why_told(
        "Fix\u{200b}es #41 in /home/\u{2060}alice/refund.rs",
        &PRIVATE,
    );
    assert_eq!(told, "Fixes issue 41 in refund.rs");
}

#[test]
fn a_directory_of_the_machine_is_cut_out_only_where_its_whole_name_stands() {
    for (why, told) in [
        ("Reads /home/al/x", "Reads x"),
        ("Reads /home/al", "Reads ."),
        ("Reads (/home/al), /home/al.", "Reads (.), .."),
        ("Reads _/home/al_", "Reads _._"),
        ("Reads /home/alice/x", "Reads /home/alice/x"),
        ("Reads /home/al-b/x", "Reads /home/al-b/x"),
        ("Reads /home/al_b/x", "Reads /home/al_b/x"),
        ("Reads /home/al.b/x", "Reads /home/al.b/x"),
        // Some scripts put no blank between words, and `\n` is a line break escaped twice.
        ("在Linux上/home/al/x", "在Linux上x"),
        ("修复了/mnt/home/al/x", "修复了x"),
        ("Reads /home/al修复", "Reads .修复"),
        (r"Failed:\n/home/al/x", r"Failed:\nx"),
        ("Reads file:///home/al/x", "Reads file://x"),
        ("Sets cwd=/home/al", "Sets cwd=."),
        ("Adds src/home/al/x", "Adds src/home/al/x"),
        ("Adds src_/home/al/x", "Adds src_/home/al/x"),
        (
            "Asks https://example.com/home/al/x",
            "Asks https://example.com/home/al/x",
        ),
        ("Builds `-I/home/al/x`", "Builds `-Ix`"),
        ("Reads /mnt/a.b/home/al/x", "Reads x"),
        ("Reads (/mnt/home/al)", "Reads (.)"),
        ("Reads file:///mnt/home/al/x", "Reads file://x"),
        ("Builds -I/mnt/home/al/x", "Builds -Ix"),
        ("Builds -II/home/al/x", "Builds -II/home/al/x"),
        ("Builds a-I/home/al/x", "Builds a-I/home/al/x"),
        (
            "Adds GET /v1/runs / or a page",
            "Adds GET /v1/runs / or a page",
        ),
    ] {
        assert_eq!(why_told(why, &["/", "", "/home/al"]), told);
    }
}

#[test]
fn a_directory_right_under_the_root_stays_beside_a_character_outside_ascii() {
    let summary = "Reads\u{3000}/root/x, `/root/y`.";
    let account = Account::new("", summary, &[], vec![], &["/root/"], Layout::StoryFirst);
    assert_eq!(account.summary, "Reads\u{3000}x, `y`.");
    for why in [
        "Adds docs/ที่/v1/root/x",
        "Asks https://example.com/指南/v1/root/x",
        "Reads /root指南/x",
    ] {
        assert_eq!(why_told(why, &["/root/"]), why);
    }
}

#[test]
fn a_summary_loses_its_attributions_before_a_closing_phrase_is_looked_for() {
    let summary = "It also fixes\nCo-authored-by: Bob <bob@example.com>\n#8 in C#";
    let account = Account::new("", summary, &[], vec![], &[], Layout::StoryFirst);
    assert_eq!(account.summary, "It also fixes\nissue 8 in C#");
}

#[test]
fn no_name_in_the_summary_is_called_and_an_address_that_holds_one_leads_where_it_led() {
    for (summary, told) in [
        (
            "Uses https://example.com/@acme/widgets of @bob",
            "Uses https://example.com/%40acme/widgets of @&#x200B;bob",
        ),
        (
            "<https://example.com/@acme>@bob",
            "<https://example.com/%40acme>@&#x200B;bob",
        ),
        (
            "[it](https://example.com/a(b)/@acme)@bob",
            "[it](https://example.com/a(b)/%40acme)@&#x200B;bob",
        ),
        (
            "[see https://example.com?a=1&amp;by=@bob]",
            "[see https://example.com?a=1&amp;by=%40bob]",
        ),
        (
            "[see https://example.com/&#64;bob] or &#x40;bob, &commat;bob &#65;",
            "[see https://example.com/%40bob] or @&#x200B;bob, @&#x200B;bob &#65;",
        ),
        (
            "Mails bob@example.com, not é@bob",
            "Mails bob@example.com, not é@&#x200B;bob",
        ),
        (
            "https://alice@example.com/@bob",
            "https://alice@&#x200B;example.com/@&#x200B;bob",
        ),
        ("https://@bob", "https://@&#x200B;bob"),
        (
            "`https://example.com/a` takes `@param`",
            "`https://example.com/a` takes `@param`",
        ),
        (
            "https://example.com/` @bob `takes `it`",
            "https://example.com/` @&#x200B;bob `takes `it`",
        ),
    ] {
        let account = Account::new("", summary, &[], vec![], &[], Layout::StoryFirst);
        assert_eq!(account.summary, told);
    }
}

#[test]
fn a_name_in_the_summary_stays_as_it_is_only_where_its_backticks_make_code() {
    let summary = "[It](https://example.com/a) runs `npm i @acme/x` when Node < 20.\n\
                   See https://example.com and `cat a | wc -l`.\nSee https://example.com";
    let account = Account::new("", summary, &[], vec![], &[], Layout::StoryFirst);
    assert_eq!(account.summary, summary);
    for summary in [
        r"Uses \` @bob \` here",
        "| ` | @bob | ` |\n|---|---|---|",
        "a <b\ntitle='`'> @bob <b title='`'>",
        "[a](x`y) @bob [b](z`w)",
        "[a](x 'b)`') @bob [b](y '`')",
        "[a](x(b)`) @bob [b](y`)",
        r"[a](x\)`) @bob [b](y`)",
        "[a][`] @bob [b][`]\n\n[`]: /a '`'",
        "ftp://example.com/` @bob `x",
        "www.example.com/` @bob `x",
        "<.`_@example.com> @bob `x",
        "https://example.com/\u{3000}` @bob `x",
    ] {
        let account = Account::new("", summary, &[], vec![], &[], Layout::StoryFirst);
        assert_eq!(account.summary, summary.replace('@', "@&#x200B;"));
    }
}

#[test]
fn a_carriage_return_alone_ends_a_line_of_the_summary() {
    let summary = "a ` @bob\r\rCo-Authored-By: Some Agent <agent@example.com>\rb ` x\r\nc";
    let account = Account::new("", summary, &[], vec![], &[], Layout::StoryFirst);
    assert_eq!(account.summary, "a ` @&#x200B;bob\n\nb ` x\nc");
}

#[test]
fn an_answer_is_its_summary_with_the_choices_below_and_nothing_without_a_summary() {
    let report = |summary: &str, assumptions: &[&str]| Report {
        title: "A title".to_owned(),
        why: "A reason.".to_owned(),
        changes: vec!["A change.".to_owned()],
        summary: summary.to_owned(),
        assumptions: assumptions.iter().map(|&one| one.to_owned()).collect(),
        reply: "A reply.".to_owned(),
        views: vec![NamedView {
            name: "cart".to_owned(),
            caption: "A caption.".to_owned(),
        }],
        no_views: "No page.".to_owned(),
    };
    let choices = [
        "Only refunds of\nexactly zero.",
        "\u{7}",
        "/home/alice/a.rs stays.",
    ];
    for (summary, assumptions, told) in [
        ("The fee.\n\nIn b.rs.", &[][..], "The fee.\n\nIn b.rs."),
        (
            "The fee.",
            &choices[..],
            "The fee.\n\n## Choices the item left open\n\n- Only refunds of exactly zero.\n- a.rs stays.",
        ),
        ("\u{7} \n", &choices[..], ""),
    ] {
        let answer = answer_of(&report(summary, assumptions), &["/home/alice"]);
        assert_eq!(answer, told);
    }
}
