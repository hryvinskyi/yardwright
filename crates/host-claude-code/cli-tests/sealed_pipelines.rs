//! A pipeline that whoever has the code of a terminal makes in the browser.

use super::*;

#[test]
fn a_pipeline_made_in_the_browser_is_one_of_the_machine_and_the_server_never_hears_of_it() {
    let lab = lab(true);
    with_the_command(&lab);
    let (mut listener, code) = taking_commands(&lab);
    let browser = browser(&lab);
    let page = Page::typed(&browser, &code);
    let step = json!({"name": "look", "does": "answer", "instructions": "Look at the blue-heron."});
    let wanted = json!({"steps": {"of": "", "title": "Only look", "steps": [step]}});
    let ask = json!({
        "about": "pipelines", "want": "change", "key": "pipeline-1", "name": "only-look",
        "wanted": wanted,
    });
    let made = page.asks(&ask.to_string())["pipelines"].clone();
    assert_eq!(made["stands"]["made"], json!(["pipeline-1"]), "{made}");
    listener.says("The pipeline only-look was made from the browser.");

    let shown = lab.yw(&["--json", "run", "pipelines", "show", "only-look"]);
    let shown: Value = serde_json::from_slice(&shown.stdout).unwrap();
    assert_eq!(shown["steps"][0]["instructions"], "Look at the blue-heron.");
    let told = lab.server.request_log();
    assert!(told.iter().all(|request| !request.contains("blue-heron")));
}
