//! Why a request was refused, in Ukrainian. A refusal that only a command, an agent or an operator meets
//! has none, and reads as the error says it.

mod candidates;
mod items;
mod people;
mod runs;
mod work;

use yw_app::AppError;
use yw_app::error::Missing;
use yw_app::ports::StoreError;
use yw_app::utc_text::utc_minute;

pub use items::too_large;

pub fn refusal(error: &AppError) -> Option<String> {
    let words = match error {
        AppError::Unauthorized => "токен не діє; увійдіть знову з чинним токеном".to_owned(),
        AppError::Forbidden => "ваша роль у цьому проєкті цього не дозволяє".to_owned(),
        AppError::NotFound(missing) => return missing_words(missing),
        AppError::Duplicate(taken) => people::taken(taken),
        AppError::ItemClosed { .. } => "цю задачу закрито, взяти її вже не можна".to_owned(),
        AppError::NotARecipient(handle) => {
            format!("{handle} — це інтеграція, повідомлень вона не отримує")
        }
        AppError::Ack(refused) => people::unacknowledged(*refused),
        AppError::Claim(refused) => work::unclaimed(refused),
        AppError::Takeover(refused) => work::not_taken_over(refused),
        AppError::HolderOnly(refused) => work::holder_only(refused),
        AppError::Review(refused) => work::not_in_review(refused),
        AppError::DropPr(refused) => work::pull_stays(refused),
        AppError::Area(refused) => work::no_such_area(refused),
        AppError::RunAnswerIncomplete => {
            "кожне запитання потребує однієї із запропонованих відповідей або ваших власних слів"
                .to_owned()
        }
        AppError::RunNoteChanged => "на це запитання прогону вже є інша відповідь".to_owned(),
        AppError::RunClaimChanged => {
            "взяту задачу поновили або взяли заново після того, як її віддали прогону, тож вона лишається, як є; подивіться на задачу й віддайте її прогону ще раз".to_owned()
        }
        AppError::RunOrder(refused) => return runs::not_asked(refused),
        AppError::Candidate(refused) => candidates::not_done(refused),
        AppError::RunWords(refused) => runs::unsaid(refused),
        AppError::RunMarks(refused) => runs::unmarked(*refused),
        AppError::WordPicture(refused) => runs::no_picture(refused),
        AppError::SavedText(refused) => people::text_not_saved(refused),
        AppError::Label(refused) => items::not_labelled(refused),
        AppError::Create(refused) => items::not_created(refused),
        AppError::SimilarItems { similar } => items::similar(similar.len()),
        AppError::Dependency(refused) => items::does_not_wait(*refused),
        AppError::Parent(refused) => items::not_part(*refused),
        AppError::Note(refused) => items::note_stays(refused),
        AppError::File(refused) => items::file_refused(refused),
        AppError::Item(refused) => return items::unfit(refused),
        AppError::UnlistedRepository { repo } => {
            format!("у проєкті немає репозиторію «{repo}»; назвіть той, що є")
        }
        AppError::Recipients(_) => "у повідомлення має бути хоча б один отримувач".to_owned(),
        AppError::ProjectMoved { to } => match to {
            Some(to) => format!(
                "цей проєкт переїхав на {to}; тут його можна лише читати, тож працюйте з ним там"
            ),
            None => "цей проєкт переїхав на інший сервер; тут його можна лише читати, тож нову адресу запитайте в його адміністратора".to_owned(),
        },
        AppError::ProjectEnds { at, by } => {
            let who = by.as_ref().map_or_else(
                || "про це попросив оператор сервера".to_owned(),
                |by| format!("хто попросив: {by}"),
            );
            format!(
                "цей проєкт буде видалено {} ({who}); доти його можна лише читати, а адміністратор ще може його залишити",
                utc_minute(*at)
            )
        }
        AppError::Project(refused) => return people::project_stays(refused),
        AppError::Membership(refused) => return people::membership_stays(refused),
        AppError::SignIn(refused) => people::not_signed_in(*refused),
        AppError::ChannelAddressInvalid(rule) => return super::rule(&rule.to_string()),
        AppError::SelfRemoval => {
            "вилучити себе з проєкту не можна; це може зробити інший адміністратор або оператор"
                .to_owned()
        }
        AppError::Tracker(refused) => return work::not_published(refused),
        AppError::PublishedThenRefused { issue, refusal } => {
            let refusal = self::refusal(refusal)?;
            format!("{refusal}; issue задачі {issue} усе ж відкрито")
        }
        AppError::Store(StoreError::Busy) => {
            "сервіс не зміг виконати запит; спробуйте ще раз".to_owned()
        }
        AppError::NotAuthor
        | AppError::Delivery(_)
        | AppError::ImportanceLimited(_)
        | AppError::RunSessionMismatch
        | AppError::RunPicture(_)
        | AppError::RunWorktreeRequired
        | AppError::ForceRelease(_)
        | AppError::RunReviewChanged
        | AppError::RunMergePending
        | AppError::Slot(_)
        | AppError::Beat(_)
        | AppError::Worktree(_)
        | AppError::Grant(_)
        | AppError::Revoke(_)
        | AppError::AskGrant(_)
        | AppError::Batch(_)
        | AppError::BranchNamedTwice { .. }
        | AppError::Wide(_)
        | AppError::Settings(_)
        | AppError::EditCheck(_)
        | AppError::Escalation(_)
        | AppError::AlreadyEscalated { .. }
        | AppError::CursorExpired { .. }
        | AppError::ChannelUnavailable
        | AppError::ChannelUnreachable
        | AppError::ConfirmWrong { .. }
        | AppError::ConfirmExpired
        | AppError::ConfirmExhausted
        | AppError::NothingToConfirm
        | AppError::Document(_)
        | AppError::Statement(_)
        | AppError::CodeTooSoon { .. }
        | AppError::StoredSettings(_)
        | AppError::TrackerToken(_)
        | AppError::TokenSeal(_)
        | AppError::Store(
            StoreError::Duplicate | StoreError::Corrupt { .. } | StoreError::Backend(_),
        ) => return None,
    };
    Some(words)
}

fn missing_words(missing: &Missing) -> Option<String> {
    let words = match missing {
        Missing::Item(item) => format!("задачі {item} немає"),
        Missing::Note(note) => format!("коментаря {note} у цієї задачі немає"),
        Missing::File(file) => format!("файлу {file} у цієї задачі немає"),
        Missing::Proposal(proposal) => format!("пропозиції {proposal} немає"),
        Missing::Candidate(start) => {
            format!("кандидата, що починається на {start}, не подавали")
        }
        Missing::RunQuestion => "цього запитання прогону вже немає".to_owned(),
        Missing::Run(run) => format!("прогону {run} серед ваших немає"),
        Missing::RunPicture(_) => "цього зображення в прогоні немає".to_owned(),
        Missing::WordPicture(_) => "цього зображення для агента прогону немає".to_owned(),
        Missing::SavedText(name) => format!("заготовки «{name}» у вас немає"),
        Missing::Label(name) => format!("мітки «{name}» у проєкті немає"),
        Missing::RunOrder(_) => "цього прохання до вашої машини вже немає".to_owned(),
        Missing::RunAsk(_) | Missing::SetupAsk(_) => {
            "цього запиту до вашої машини вже немає: його зберігають хвилину".to_owned()
        }
        Missing::Thread(thread) => format!("розмови {thread} немає"),
        Missing::Message(message) => format!("повідомлення {message} немає"),
        Missing::Member(handle) => format!("учасника {handle} немає"),
        Missing::Invitation(_) => "цього запрошення вже немає".to_owned(),
        Missing::Project(slug) => format!("проєкту «{slug}» немає"),
        Missing::Repository(repo) => format!("у проєкті немає репозиторію «{repo}»"),
        Missing::Branch(branch) => format!("«{branch}» — це не гілка"),
        Missing::Grant(_)
        | Missing::Session(_)
        | Missing::Token(_)
        | Missing::Action(_)
        | Missing::Document(_)
        | Missing::DocumentVersion(_)
        | Missing::DocumentConflict(_) => return None,
    };
    Some(words)
}
