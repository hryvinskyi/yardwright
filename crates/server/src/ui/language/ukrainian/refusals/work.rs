//! Why a claim, a pull request of one or the item's issue in the tracker stays as it is.

use yw_app::error::TrackerRefused;
use yw_app::named::Refusal;
use yw_domain::claim::{ClaimRefused, HolderOnly, TakeoverRefused};
use yw_domain::handle::Handle;
use yw_domain::handover::ClaimKind;
use yw_domain::ids::ItemId;
use yw_domain::review::{DropRefused, ReviewRefused};
use yw_domain::settings::AreaLookupError;

/// Who is in the way; a refusal that names nobody is worded without them.
fn holder(member: Option<&Handle>) -> &str {
    member.map_or("інший учасник", Handle::as_str)
}

pub fn unclaimed(refused: &Refusal<ClaimRefused>) -> String {
    let who = holder(refused.member.as_ref());
    match &refused.reason {
        ClaimRefused::RunConflict => "задачу взяла інша сесія або інший прогін".to_owned(),
        ClaimRefused::HeldBy { .. } => format!("задачу вже взято, у кого вона: {who}"),
        ClaimRefused::Stale { .. } => {
            format!("задачу взято, але від {who} давно нічого не чути; її можна перебрати")
        }
        ClaimRefused::AreaHeld { area, .. } => {
            format!("ділянку {area} вже взято, у кого вона: {who}")
        }
        ClaimRefused::UnknownArea { area } => no_area(area),
        ClaimRefused::WideOverlap { area, .. } => wide_overlap(area, who),
        ClaimRefused::WideAndHeld { area } => wide_and_held(area),
        ClaimRefused::AreaWaited {
            area, item, own, ..
        } => waited(area, *item, *own, who),
        ClaimRefused::KindFixed { kind } => {
            let kind = match kind {
                ClaimKind::Feature => "нову роботу",
                ClaimKind::Debt => "роботу з боргом",
            };
            format!("задачу взято як {kind}; щоб змінити це, звільніть її та візьміть знову")
        }
    }
}

pub fn not_taken_over(refused: &Refusal<TakeoverRefused>) -> String {
    let who = holder(refused.member.as_ref());
    match &refused.reason {
        TakeoverRefused::NothingToTake => {
            "цієї задачі зараз ніхто не має; просто візьміть її".to_owned()
        }
        TakeoverRefused::OwnClaim => {
            "ця задача вже ваша; щоб поновити її, візьміть її ще раз".to_owned()
        }
        TakeoverRefused::NotStale { .. } => {
            format!("над задачею працюють, у кого вона: {who}; краще напишіть повідомлення")
        }
        TakeoverRefused::AreaHeld { area, .. } => {
            format!("ділянку {area} вже взято, у кого вона: {who}")
        }
        TakeoverRefused::UnknownArea { area } => no_area(area),
        TakeoverRefused::WideOverlap { area, .. } => wide_overlap(area, who),
        TakeoverRefused::WideAndHeld { area } => wide_and_held(area),
        TakeoverRefused::AreaWaited {
            area, item, own, ..
        } => waited(area, *item, *own, who),
    }
}

fn no_area(area: &impl std::fmt::Display) -> String {
    format!("ділянки {area} у проєкті немає")
}

fn wide_overlap(area: &impl std::fmt::Display, who: &str) -> String {
    format!("ділянка {area} вже входить до широко взятої задачі, у кого вона: {who}")
}

fn wide_and_held(area: &impl std::fmt::Display) -> String {
    format!("ділянку {area} не можна водночас узяти й назвати серед широко взятих")
}

fn waited(area: &impl std::fmt::Display, item: ItemId, own: bool, who: &str) -> String {
    if own {
        format!("на ділянку {area} вже чекає ваша взята задача {item}")
    } else {
        format!("на ділянку {area} вже чекає взята задача {item}, у кого вона: {who}")
    }
}

pub fn holder_only(refused: &Refusal<HolderOnly>) -> String {
    held(&refused.reason, refused.member.as_ref())
}

fn held(reason: &HolderOnly, member: Option<&Handle>) -> String {
    match reason {
        HolderOnly::NoClaim => "цієї задачі зараз ніхто не має".to_owned(),
        HolderOnly::NotHolder { .. } => {
            format!(
                "це може зробити лише той, у кого задача: {}",
                holder(member)
            )
        }
    }
}

pub fn not_in_review(refused: &Refusal<ReviewRefused>) -> String {
    let member = refused.member.as_ref();
    match &refused.reason {
        ReviewRefused::HolderOnly(reason) => held(reason, member),
        ReviewRefused::Stale => {
            "від вас давно нічого не чути, тож задача могла перейти до іншого; візьміть її знову, а тоді просіть рев’ю".to_owned()
        }
        ReviewRefused::RecordedElsewhere { item, .. } => format!(
            "цей pull request уже записано до задачі {item}, у кого вона: {}",
            holder(member)
        ),
        ReviewRefused::UnknownRepository { pr } => {
            format!("pull request {pr} не з репозиторіїв цього проєкту")
        }
    }
}

pub fn pull_stays(refused: &Refusal<DropRefused>) -> String {
    match &refused.reason {
        DropRefused::HolderOnly(reason) => held(reason, refused.member.as_ref()),
        DropRefused::NotRecorded { pr } => format!("pull request {pr} до цієї задачі не записано"),
    }
}

pub fn no_such_area(refused: &AreaLookupError) -> String {
    match refused {
        AreaLookupError::Malformed { text } => format!("«{text}» — це не назва ділянки"),
        AreaLookupError::NotFound { text } => format!("ділянки «{text}» у проєкті немає"),
        AreaLookupError::Ambiguous { text, .. } => format!(
            "ділянка «{text}» є в кількох репозиторіях; назвіть одну як репозиторій:ділянка"
        ),
    }
}

/// Why the item's issue is not opened; none for what belongs to the tracker's settings and to what agents
/// file.
pub fn not_published(refused: &TrackerRefused) -> Option<String> {
    let words = match refused {
        TrackerRefused::NoToken { .. } => {
            "цей проєкт пише в GitHub токеном кожного учасника, а вашого токена yw не має, тож нічого не змінилося; збережіть його командою yw tracker token set"
        }
        TrackerRefused::TokenRefusedNow { .. } => {
            "GitHub не прийняв ваш токен, тож нічого не змінилося; створіть новий або ввійдіть знову командою gh auth login і збережіть його командою yw tracker token set"
        }
        TrackerRefused::Paused { .. } => {
            "GitHub просить робити менше запитів із вашим токеном, тож нічого не змінилося; спробуйте пізніше"
        }
        TrackerRefused::CallFailed => {
            "не вдалося відкрити issue задачі на GitHub, тож нічого не змінилося; спробуйте за хвилину"
        }
        TrackerRefused::NoTracker => {
            "цей проєкт не пише задач у жоден трекер, тож опублікувати її нікуди"
        }
        TrackerRefused::ItemClosed => "цю задачу закрито, тож її не публікують",
        TrackerRefused::Untracked { reference } => {
            return Some(format!(
                "посилання задачі {reference} не веде до issue в репозиторіях із налаштувань трекера, тож yw її не публікує"
            ));
        }
        TrackerRefused::ReaderWithoutToken { .. }
        | TrackerRefused::ReaderUnknown { .. }
        | TrackerRefused::NoConnection
        | TrackerRefused::BoardUnreachable
        | TrackerRefused::RepoUnreadable { .. }
        | TrackerRefused::KeyTaken { .. }
        | TrackerRefused::LabelTarget
        | TrackerRefused::LabelProof
        | TrackerRefused::LabelConflict
        | TrackerRefused::UnknownOption(_)
        | TrackerRefused::OwnsItems
        | TrackerRefused::OwnsForge
        | TrackerRefused::UnknownRepo { .. }
        | TrackerRefused::Off
        | TrackerRefused::NotRetryable { .. }
        | TrackerRefused::NotCancellable { .. } => return None,
    };
    Some(words.to_owned())
}
