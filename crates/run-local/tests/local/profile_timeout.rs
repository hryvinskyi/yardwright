use super::*;
use yw_run::AgentProfile;

#[test]
fn a_role_timeout_shortens_the_child_deadline_and_ends_its_descendants() {
    let bench = Bench::new();
    let run = RunKey::parse("r-1").unwrap();
    let own = |name: &str| std::env::var_os(name);
    let agents = Agents::new(
        Environment::new(&own, &[]),
        Duration::from_secs(2),
        Arc::default(),
    );
    let script = Script("set -m; sleep 300 & echo $! > command; while :; do sleep 0.1; done");
    let records = bench.kept();
    let place = Place {
        owner: Owner::run(&run),
        tree: bench.tree.path(),
        records: &records,
    };
    for (role, total, expected) in [(1, 5, true), (5, 1, false)] {
        let profile = AgentProfile {
            timeout: Some(time::Duration::seconds(role)),
            ..AgentProfile::default()
        };
        let order = Order {
            prompt: "",
            work: Work::Review,
            budget: None,
            profile: &profile,
            readable: &[],
        };
        let agent = Agent {
            program: &script,
            environment: &AgentEnvironment::default(),
        };
        let launched = agents.launch(agent, &order, place, Duration::from_secs(total));
        assert!(launched.took < Duration::from_secs(4), "{launched:?}");
        assert!(!runs(&bench.tree.path().join("command")));
        assert!(
            match launched.outcome {
                Outcome::RoleTimedOut => expected,
                Outcome::OutOfTime => !expected,
                _ => false,
            },
            "{launched:?}"
        );
    }
}
