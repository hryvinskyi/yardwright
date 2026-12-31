//! The outside channels the use cases tell members through, built from the configuration: one
//! sender per configured kind, the Telegram bot's inbox when there is a bot, what sends a letter when
//! there is a mail server, and the public address every notice links below.

use std::sync::Arc;

use thiserror::Error;

use yw_app::ports::{ChannelRegistry, ChannelSender, LinkInbox, Mailer};
use yw_app::public_url::PublicUrl;
use yw_domain::notify::ChannelKind;
use yw_notify::{EmailSender, NotifyError, SlackSender, TelegramBot};

use crate::config::NotifyConfig;

/// What the use cases are given of the channels: the senders, the inbox and the public address.
/// The default sends on no channel.
#[derive(Clone, Default)]
pub struct NotifyParts {
    /// One sender per configured kind.
    pub channels: Arc<ChannelRegistry>,
    /// The Telegram bot's inbox, when there is a bot.
    pub link_inbox: Option<Arc<dyn LinkInbox>>,
    /// What sends letters, when there is a mail server.
    pub mailer: Option<Arc<dyn Mailer>>,
    /// The address members open yw at, when any channel is configured.
    pub public_url: Option<PublicUrl>,
}

/// A configured channel whose adapter could not be built. It names the channel and why, never a
/// configured value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("the {} channel could not be set up: {source}", .channel.key())]
pub struct ChannelSetupError {
    /// The channel.
    pub channel: ChannelKind,
    /// Why.
    pub source: NotifyError,
}

/// The channels `config` configures; none when it is `None`. Build them once per process: the
/// inbox keeps the bot's read position, so a second one would answer its messages again.
///
/// # Errors
/// [`ChannelSetupError`] naming the first channel whose adapter could not be built.
pub fn notify_parts(config: Option<&NotifyConfig>) -> Result<NotifyParts, ChannelSetupError> {
    let Some(config) = config else {
        return Ok(NotifyParts::default());
    };
    let mut senders: Vec<Arc<dyn ChannelSender>> = Vec::new();
    let mut link_inbox: Option<Arc<dyn LinkInbox>> = None;
    let mut mailer: Option<Arc<dyn Mailer>> = None;
    if let Some(slack) = &config.slack {
        let sender =
            SlackSender::new(&slack.api, slack.token.clone()).map_err(setup(ChannelKind::Slack))?;
        senders.push(Arc::new(sender));
    }
    if let Some(telegram) = &config.telegram {
        let bot = TelegramBot::new(&telegram.api, telegram.token.clone(), telegram.name.clone())
            .map_err(setup(ChannelKind::Telegram))?;
        senders.push(Arc::new(bot.sender()));
        link_inbox = Some(Arc::new(bot.inbox()));
    }
    if let Some(email) = &config.email {
        let sender = EmailSender::new(email.clone()).map_err(setup(ChannelKind::Email))?;
        let sender = Arc::new(sender);
        senders.push(sender.clone());
        mailer = Some(sender);
    }
    Ok(NotifyParts {
        channels: Arc::new(ChannelRegistry::new(senders)),
        link_inbox,
        mailer,
        public_url: Some(config.public_url.clone()),
    })
}

fn setup(channel: ChannelKind) -> impl Fn(NotifyError) -> ChannelSetupError {
    move |source| ChannelSetupError { channel, source }
}
