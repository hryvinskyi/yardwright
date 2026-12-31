//! A listener that its member asks in the browser to listen no more.

use super::setups::answer;
use super::*;

#[test]
fn a_listener_ends_when_the_browser_asks_while_its_run_goes_on_and_a_start_goes_on_waiting() {
    let lab = lab(true);
    let _ends = Ends(&lab);
    let bin = lab.bin.display();
    append(
        &lab,
        &format!(
            "[[run.prepare]]\nname = \"install\"\ncommand = \"touch {bin}/begun; until test -e {bin}/may-end || ! test -d {bin}; do sleep 0.05; done\"\n"
        ),
    );
    let (_, first) = new_item(&lab, 281);
    let (_, second) = new_item(&lab, 282);
    let mut listener = Listener::start(&lab, &["--at-once", "1"]);
    let browser = browser(&lab);
    ask_to_start(&browser, first, &[]);
    let key = listener.started(first);
    until("the run is at work", || lab.bin.join("begun").exists());
    let waits = ask_to_start(&browser, second, &[]);

    assert_eq!(answer(&browser, &json!({"want": "end"})), "ends");
    let (code, printed, errors) = listener.ended();
    assert_eq!(code, Some(0), "{printed}{errors}");
    let last = format!(
        "You asked in the browser to stop listening.\nNo longer listening. Still running here: {key} of #{first}.\n"
    );
    assert!(printed.ends_with(&last), "{printed}");
    let left = control(&browser);
    assert_eq!(left["listeners"], json!([]));
    let orders = left["orders"].as_array().unwrap();
    assert_eq!(orders.len(), 1, "{left}");
    assert_eq!(
        (&orders[0]["id"], &orders[0]["standing"]),
        (&json!(waits), &json!("waiting"))
    );

    fs::write(lab.bin.join("may-end"), "").unwrap();
    until("the pull request is open", || {
        stands(&lab, first, &key) == Some(RunState::WaitingForPerson)
    });
    Listener::start(&lab, &["--at-once", "1"]).started(second);
}
