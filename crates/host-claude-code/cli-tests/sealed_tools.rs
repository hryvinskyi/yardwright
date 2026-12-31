//! What the agents of a machine are given, read and changed by whoever has the code of its terminal.

use super::*;

/// The settings that give the usual agent a variable.
const GIVEN: &str = "[run.implementer_profile]\nenvironment = { LOG_LEVEL = \"debug-5417\" }";

impl Page<'_> {
    fn tools(&self) -> Value {
        self.asks(r#"{"about":"tools","want":"read"}"#)["tools"].clone()
    }

    /// The answer to somebody who just read what agents are given, and wants them to be given this
    /// `despite` these runs.
    fn gives(&self, key: &str, wanted: &Value, despite: &[&str]) -> Value {
        let ask = json!({
            "about": "tools", "want": "change", "key": key,
            "seen": self.tools()["stands"]["digest"], "wanted": wanted, "despite": despite,
        });
        self.asks(&ask.to_string())["tools"].clone()
    }
}

/// Has the usual agent be given these variables, and a server that it is not told of.
fn variables(rows: &Value) -> Value {
    let is = json!({"address": {"url": "https://tools.example.com/mcp", "headers": []}});
    let agent = json!({"agent": {"role": "implementer"}, "environment": rows, "servers": null});
    json!({"servers": [{"was": null, "name": "blue-heron", "is": is}], "agents": [agent]})
}

#[test]
fn a_run_has_what_its_profile_was_given_in_the_browser_and_the_server_never_hears_of_it() {
    let lab = lab(true);
    let agent = lab.bin.join("claude");
    let script = fs::read_to_string(&agent).unwrap();
    let args = "echo \"$*\" > \"$here/$what-args-$n\"\n";
    assert!(script.contains(args));
    let keeps = "echo \"${LOG_LEVEL-none}\" > \"$here/$what-level-$n\"\n\
                 while [ $# -gt 0 ]; do\n  \
                 if [ \"$1\" = --mcp-config ]; then cat \"$2\" > \"$here/$what-servers-$n\"; fi\n  \
                 shift\ndone\n";
    fs::write(agent, script.replace(args, &format!("{args}{keeps}"))).unwrap();
    let quick =
        "[run.profiles.quick.implementer_profile]\nmodel = \"example-quick\" # the cheap one\n";
    configured(&lab, quick);
    let before = says(&lab);
    let (mut listener, code) = taking_commands(&lab);
    let browser = browser(&lab);
    let page = Page::typed(&browser, &code);

    let mut wanted = variables(&json!([{"was": null, "name": "LOG_LEVEL", "value": "trace-8804"}]));
    wanted["agents"][0]["agent"]["profile"] = json!("quick");
    wanted["agents"][0]["servers"] = json!(["blue-heron"]);
    let given = page.gives("tools-1", &wanted, &[]);
    assert_eq!(given["stands"]["made"], json!(["tools-1"]), "{given}");
    let options = format!(
        "{quick}environment = {{ LOG_LEVEL = \"trace-8804\" }}\ntool_servers = [\"blue-heron\"]\n"
    );
    let after = says(&lab);
    let server =
        "\n[[run.tool_servers]]\nname = \"blue-heron\"\nurl = \"https://tools.example.com/mcp\"\n";
    assert!(after.contains(server), "{after}");
    let rest = after.replacen(server, "", 1).replacen(&options, quick, 1);
    assert_eq!(rest, before);
    let line = listener.says("changed from the browser");
    assert!(
        line.contains(": tool servers, variables of agents. "),
        "{line}"
    );

    let ran = lab.yw(&[
        "run",
        &lab.item(454, "Skip refunds of zero"),
        "--profile",
        "quick",
    ]);
    let (out, why) = (text(&ran.stdout), text(&ran.stderr));
    assert!(out.contains("waits for you on acme/api#"), "{out}{why}");
    let kept = |what: &str| fs::read_to_string(lab.bin.join(what)).unwrap();
    assert_eq!(kept("implement-level-1"), "trace-8804\n");
    let servers = kept("implement-servers-1");
    assert!(
        servers.contains("https://tools.example.com/mcp"),
        "{servers}"
    );

    let told = lab.server.request_log();
    assert!(told.iter().any(|request| request.contains("sealed")));
    let printed = listener.printed().clone();
    for word in ["LOG_LEVEL", "trace-8804", "blue-heron", "tools.example.com"] {
        assert!(!told.iter().any(|request| request.contains(word)), "{word}");
        assert!(!printed.contains(word), "{word}: {printed}");
    }
}

#[test]
fn a_run_that_holds_a_variable_is_in_the_way_of_taking_it_and_not_of_another_value() {
    let lab = lab(true);
    let _ends = Ends(&lab);
    configured(&lab, GIVEN);
    fs::write(lab.bin.join("ask-implement"), "").unwrap();
    let asks = Lab::key(&lab.yw(&["run", &lab.item(452, "Skip refunds of zero")]));
    let (_listener, code) = taking_commands(&lab);
    let browser = browser(&lab);
    let page = Page::typed(&browser, &code);

    let other = json!([{"was": 0, "name": "LOG_LEVEL", "value": "trace-8804"}]);
    let given = page.gives("tools-1", &variables(&other), &[]);
    assert!(given["stands"].is_object(), "{given}");
    let before = says(&lab);
    assert!(before.contains("trace-8804") && before.contains("blue-heron"));
    let nothing = json!({"servers": null, "agents": [
        {"agent": {"role": "implementer"}, "environment": [], "servers": null},
    ]});
    let refused = at_work_are(&[(&asks, "holds_variable")]);
    assert_eq!(page.gives("tools-2", &nothing, &[]), refused);
    assert_eq!(says(&lab), before);
    let taken = page.gives("tools-2", &nothing, &[&asks]);
    assert_eq!(taken["stands"]["made"], json!(["tools-1", "tools-2"]));
    assert!(!says(&lab).contains("LOG_LEVEL"));
}

#[test]
fn a_run_that_sends_a_header_is_in_the_way_of_emptying_it_and_of_another_address() {
    let lab = lab(true);
    let _ends = Ends(&lab);
    configured(
        &lab,
        "[[run.tool_servers]]\nname = \"docs\"\nurl = \"https://tools.example.com/mcp\"\n\
         headers = { Authorization = \"DOCS_KEY\" }\n\
         [run.implementer_profile]\ntool_servers = [\"docs\"]\n\
         environment = { DOCS_KEY = \"key-5417\" }",
    );
    fs::write(lab.bin.join("ask-implement"), "").unwrap();
    let asks = Lab::key(&lab.yw(&["run", &lab.item(455, "Skip refunds of zero")]));
    let before = says(&lab);
    let (_listener, code) = taking_commands(&lab);
    let browser = browser(&lab);
    let page = Page::typed(&browser, &code);

    let empty = json!([{"was": 0, "name": "DOCS_KEY", "value": ""}]);
    let emptied = json!({"servers": null, "agents": [
        {"agent": {"role": "implementer"}, "environment": empty, "servers": null},
    ]});
    let headers = json!([{"name": "Authorization", "variable": "DOCS_KEY"}]);
    let is = json!({"address": {"url": "https://other.example.com/mcp", "headers": headers}});
    let moved = json!({"servers": [{"was": 0, "name": "docs", "is": is}], "agents": []});
    for (key, wanted, why) in [
        ("tools-1", emptied, "holds_variable"),
        ("tools-2", moved, "holds_server"),
    ] {
        assert_eq!(page.gives(key, &wanted, &[]), at_work_are(&[(&asks, why)]));
    }
    assert_eq!(says(&lab), before);
}

#[test]
fn a_run_whose_yw_reads_no_file_with_what_agents_are_given_is_named_before_the_first_of_it() {
    let lab = lab(true);
    let _ends = Ends(&lab);
    let works = at_work(&lab, &lab.item(453, "Skip refunds of zero"));
    without_mark(&lab, &works, "knows_environment_and_tool_servers");
    let before = says(&lab);
    let (_listener, code) = taking_commands(&lab);
    let browser = browser(&lab);
    let page = Page::typed(&browser, &code);
    let first = variables(&json!([]));
    let older = at_work_are(&[(&works, "led_by_an_older_yw")]);
    assert_eq!(page.gives("tools-1", &first, &[]), older);
    assert_eq!(says(&lab), before);
    let given = page.gives("tools-1", &first, &[&works]);
    assert_eq!(given["stands"]["made"], json!(["tools-1"]), "{given}");
    assert!(says(&lab).contains("blue-heron"));
}
