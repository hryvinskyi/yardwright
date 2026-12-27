use super::*;

#[test]
fn only_what_the_same_request_may_not_meet_again_is_waited_out() {
    for (failure, passes) in [
        (
            Failure::unreachable("network", "The server was not reached."),
            true,
        ),
        (Failure::refused("too_many_attempts", "Slow down."), true),
        (Failure::unreachable("client_too_old", "Update yw."), false),
        (
            Failure::unreachable("server_too_old", "Update the server."),
            false,
        ),
        (Failure::config("unauthorized", "Sign in again."), false),
        (Failure::refused("not_found", "There is none."), false),
    ] {
        let kept = failure.clone();
        let expected = if passes { Ok(()) } else { Err(kept) };
        assert_eq!(passing(failure), expected);
    }
}
