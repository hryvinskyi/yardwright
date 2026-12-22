use std::time::Duration;

use yw_secret::model::Declined;
use yw_secret::ports::{Authenticator, Withdrawal};

use super::SystemAuthentication;

#[test]
fn where_the_system_cannot_ask_nobody_is_confirmed() {
    let silent = SystemAuthentication { interaction: false };

    assert_eq!(
        silent.confirm(
            "a yw test",
            Duration::from_secs(120),
            &Withdrawal::default()
        ),
        Err(Declined::Refused)
    );
}
