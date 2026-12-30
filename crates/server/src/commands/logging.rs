//! What the server writes to its log, and from which of its parts.

use tracing::Subscriber;
use tracing::level_filters::LevelFilter;
use tracing_subscriber::filter::Targets;
use tracing_subscriber::fmt::MakeWriter;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

/// The crates whose own lines are written only from a warning up, whatever `YW_LOG` says: the
/// HTTP, TLS and mail clients, which log what they send at debug.
pub(super) const CLIENT_TARGETS: [&str; 6] =
    ["reqwest", "hyper", "hyper_util", "h2", "rustls", "lettre"];

pub(super) fn log_to_stderr(level: LevelFilter) {
    logger(level, std::io::stderr).init();
}

/// The log of every command: JSON lines into `writer`, yw's own up to `level`, and those of the
/// HTTP, TLS and mail clients up to a warning at most.
pub fn logger<W>(level: LevelFilter, writer: W) -> impl Subscriber + Send + Sync + 'static
where
    W: for<'w> MakeWriter<'w> + Send + Sync + 'static,
{
    tracing_subscriber::registry()
        .with(
            tracing_subscriber::fmt::layer()
                .json()
                .with_current_span(false)
                .with_span_list(false)
                .with_writer(writer),
        )
        .with(log_targets(level))
}

/// The level of each target: `level` for all, and no more than a warning for the clients'.
pub(super) fn log_targets(level: LevelFilter) -> Targets {
    let clients = level.min(LevelFilter::WARN);
    Targets::new()
        .with_default(level)
        .with_targets(CLIENT_TARGETS.map(|target| (target, clients)))
}

#[cfg(test)]
mod tests {
    use tracing::Level;

    use super::*;

    #[test]
    fn a_quieter_level_than_a_warning_quiets_the_clients_as_much() {
        for level in [LevelFilter::ERROR, LevelFilter::OFF] {
            let targets = log_targets(level);
            assert!(
                !targets.would_enable("reqwest::connect", &Level::WARN),
                "{level}"
            );
            assert_eq!(
                targets.would_enable("reqwest::connect", &Level::ERROR),
                targets.would_enable("yw_server::serve", &Level::ERROR),
                "{level}"
            );
        }
    }
}
