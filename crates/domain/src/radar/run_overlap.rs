use super::*;

#[test]
fn same_member_collision_checks_both_claims_for_run_ownership() {
    let settings = radar_settings();
    let contract = "packages/billing/src/Api/Money.php";
    let (a, a_entries) = footprint(1, "api", &[contract], 0);
    let (b, b_entries) = footprint(2, "api", &[contract, "packages/search/src/Index.php"], 0);
    let entries = [a_entries.clone(), b_entries].concat();
    let paths = a_entries.into_iter().map(|entry| entry.path).collect();
    let footprints = [a, b];
    for (first, second) in [(Some("run-a"), None), (None, Some("run-b"))] {
        let mut claims = [claim(1, ALICE, &[], 0), claim(2, ALICE, &[], 0)];
        claims[0].run = first.map(str::to_owned);
        claims[1].run = second.map(str::to_owned);
        let scene = RadarScene {
            claims: &claims,
            footprints: &footprints,
            settings: &settings,
            now: at(1),
        };
        let expected = |kind| {
            Overlap::new(
                kind,
                [ItemId(1), ItemId(2)].into(),
                None,
                qualified_set(&[&format!("api:{contract}")]),
            )
            .unwrap()
        };
        assert_eq!(
            scene.same_file(ItemId(1), &paths, &entries),
            [expected(OverlapKind::SameFile)].into()
        );
        assert_eq!(scene.contracts(), [expected(OverlapKind::Contract)].into());
    }
}
