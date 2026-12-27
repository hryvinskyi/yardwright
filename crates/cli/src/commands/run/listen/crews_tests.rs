use yw_domain::run::pipeline::PipelineName;

use super::*;

#[test]
fn which_pipelines_are_left_out_is_said_once_and_again_when_it_changes() {
    let mut crews = Crews::default();
    let mut said = |names: &[&str]| {
        let names = names.iter().map(|name| PipelineName::parse(name).unwrap());
        crews.left_out(names.collect())
    };
    assert_eq!(said(&[]), None);
    let first = said(&["plan", "quick"]).unwrap();
    assert!(first.contains("plan, quick"), "{first}");
    assert_eq!(said(&["plan", "quick"]), None);
    let fewer = said(&["quick"]).unwrap();
    assert!(!fewer.contains("plan"), "{fewer}");
    assert!(said(&[]).is_some(), "none is left out any more");
    assert_eq!(said(&[]), None);
}
