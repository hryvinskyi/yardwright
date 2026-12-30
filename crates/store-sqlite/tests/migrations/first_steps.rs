use std::collections::BTreeSet;

use super::*;

use yw_domain::first_steps::FirstStep;

#[tokio::test]
async fn what_members_did_before_the_upgrade_counts_and_a_browser_or_an_integration_does_not() {
    let member = |id: u64, role: &str| {
        format!(
            "INSERT INTO members (project_id,id,handle,display_name,external_login,role,created_at) \
             VALUES (1,{id},'member-{id}','Member',NULL,'{role}',0);"
        )
    };
    let session = |member: u64, agent: &str| {
        format!(
            "INSERT INTO sessions (project_id,id,member_id,host,label,agent,push,last_seen) \
             VALUES (1,{member},{member},'some-mac','main','{agent}',0,0);"
        )
    };
    let run = |member: u64, state: &str| {
        format!(
            "INSERT INTO runs (project_id,run,member_id,seq,state,held_up,round,started_at,\
             reported_at) VALUES (1,'r-{member:012}',{member},1,'{state}',0,1,10,20);"
        )
    };
    let mut rows = items_at_first_schema(&[]);
    for (id, role) in [
        (12, "member"),
        (13, "member"),
        (14, "member"),
        (15, "member"),
        (16, "importer"),
    ] {
        rows.push_str(&member(id, role));
    }
    rows.push_str(&session(11, "browser"));
    rows.push_str(&session(12, "some-agent"));
    rows.push_str(&session(16, "some-agent"));
    rows.push_str(
        "INSERT INTO run_listeners (project_id,member_id,checkout,machine,host,repository,room,\
         resting,seen_at) VALUES (1,13,'a','b','some-mac','web',1,'[]',20);",
    );
    rows.push_str(&run(14, "merged"));
    rows.push_str(&run(15, "stopped"));

    let (_dir, path) = database_at(67, &rows).await;
    let store = open(&path).await.unwrap();
    let mut tx = store.read().await.unwrap();
    let came_through = [
        FirstStep::SignedIn,
        FirstStep::AgentReady,
        FirstStep::PullRequest,
    ];
    for (id, taken) in [
        (11, &[][..]),
        (12, &[FirstStep::SignedIn]),
        (13, &[FirstStep::SignedIn, FirstStep::Listens]),
        (14, &came_through),
        (15, &[FirstStep::SignedIn]),
        (16, &[]),
    ] {
        let kept = tx.first_steps(ProjectId(1), MemberId(id)).await.unwrap();
        assert_eq!(kept, taken.iter().copied().collect::<BTreeSet<_>>(), "{id}");
    }
}
