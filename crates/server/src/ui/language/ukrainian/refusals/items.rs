//! Why an item, or something of it, stays as it is.

use yw_app::LabelRefused;
use yw_domain::dependency::DependencyRefused;
use yw_domain::ids::FileId;
use yw_domain::item::{
    AttachedFile, CreateRefused, FileRefused, FileSize, ItemError, NoteRefused, ParentRefused,
    Stage, StaysBecause,
};
use yw_domain::label::{LabelName, LabellingRefused, MOST_LABELS, MOST_ON_ITEM};

use crate::ui::language::ukrainian::rule;
use crate::ui::language::{Amount, size_words};

pub fn not_labelled(refused: &LabelRefused) -> String {
    match refused {
        LabelRefused::NameTaken { name } => {
            format!("мітка «{name}» у проєкті вже є; дайте цій іншу назву або змініть ту")
        }
        LabelRefused::Full => {
            format!(
                "міток у проєкті вже найбільше, скільки може бути: {MOST_LABELS}; спершу видаліть якусь"
            )
        }
        LabelRefused::Unknown { name, labels } if labels.is_empty() => {
            format!("мітки «{name}» у проєкті немає, як і жодної іншої; спершу створіть її")
        }
        LabelRefused::Unknown { name, labels } => {
            let names: Vec<&str> = labels.iter().map(LabelName::as_str).collect();
            format!(
                "мітки «{name}» у проєкті немає; спершу створіть її або назвіть одну з тих, що є: {}",
                names.join(", ")
            )
        }
        LabelRefused::OnItem { refused, .. } => match refused {
            LabellingRefused::BothWays(name) => {
                format!("мітку «{name}» попросили водночас додати і прибрати")
            }
            LabellingRefused::TooMany => format!("міток у задачі щонайбільше {MOST_ON_ITEM}"),
        },
    }
}

pub fn not_created(refused: &CreateRefused) -> String {
    match refused {
        CreateRefused::UnlistedRepository { remote } => {
            format!("посилання називає репозиторій {remote}, а в проєкті його немає")
        }
        CreateRefused::RepositoryDiffers { asked } => format!(
            "посилання називає інший репозиторій, не {asked}; не називайте репозиторій або назвіть той, що в посиланні"
        ),
    }
}

pub fn similar(count: usize) -> String {
    let look = count.in_ukrainian([
        "відкрита задача схожа на цю",
        "відкриті задачі схожі на цю",
        "відкритих задач схожі на цю",
    ]);
    format!("{count} {look}; скажіть, як нова робота пов’язана з кожною, і надішліть ще раз")
}

pub fn does_not_wait(refused: DependencyRefused) -> String {
    match refused {
        DependencyRefused::SelfDependency => "задача не може чекати на саму себе",
        DependencyRefused::Cycle => {
            "та задача вже чекає на цю, напряму або через інші, тож вони чекали б одна на одну вічно"
        }
    }
    .to_owned()
}

pub fn not_part(refused: ParentRefused) -> String {
    match refused {
        ParentRefused::Itself => "задача не може бути частиною самої себе",
        ParentRefused::Cycle => {
            "та задача вже є частиною цієї, напряму або через інші, тож кожна була б частиною другої"
        }
    }
    .to_owned()
}

pub fn note_stays(refused: &NoteRefused) -> String {
    match refused {
        NoteRefused::NotYours => "змінити чи видалити коментар може лише його автор",
        NoteRefused::Stays(StaysBecause::Published) => {
            "цей коментар є також в issue задачі, а там yw нічого не змінює; напишіть інший"
        }
        NoteRefused::Stays(StaysBecause::FromTracker) => {
            "цей коментар прочитано з трекера; змініть його там"
        }
        NoteRefused::Stays(StaysBecause::Recorded) => {
            "цей коментар записала програма і читає його знову, тож він лишається, як є"
        }
        NoteRefused::EditedMeanwhile => {
            "коментар змінили після того, як ви його відкрили; прочитайте його ще раз і тоді змінюйте"
        }
    }
    .to_owned()
}

pub fn file_refused(refused: &FileRefused) -> String {
    match refused {
        FileRefused::Empty => "файл порожній, додавати нічого".to_owned(),
        FileRefused::TooLarge => too_large(AttachedFile::MOST_BYTES),
        FileRefused::TooMany { limit } => {
            format!("файлів тут уже найбільше, скільки може бути: {limit}; спершу приберіть якийсь")
        }
        FileRefused::TooManyOnNote => {
            format!(
                "файлів у коментарі щонайбільше {}",
                AttachedFile::MOST_ON_NOTE
            )
        }
        FileRefused::Gone { files } => gone(files),
        FileRefused::Full { limit: 0, .. } => {
            "цей сервер не приймає файлів; дозволити їх може його оператор".to_owned()
        }
        FileRefused::Full { limit, used } => format!(
            "файли проєкту займають {} із дозволених {}, і цей не вміщається; приберіть якісь або попросіть більше місця в оператора сервера",
            size_words(FileSize(*used)),
            size_words(FileSize(*limit))
        ),
        FileRefused::KeyTaken => {
            "під цим ключем уже є інший файл; надішліть цей під власним".to_owned()
        }
        FileRefused::NotYours => {
            "прибрати файл може лише той, хто його додав, або адміністратор".to_owned()
        }
    }
}

/// That a file is longer than the `most` bytes it may be.
pub fn too_large(most: u64) -> String {
    format!("файл може мати щонайбільше {}", size_words(FileSize(most)))
}

fn gone(files: &[FileId]) -> String {
    let names: Vec<String> = files.iter().map(ToString::to_string).collect();
    files
        .len()
        .in_ukrainian([
            "файл {files} уже не чекає на цей коментар; додайте його ще раз",
            "файли {files} уже не чекають на цей коментар; додайте їх ще раз",
            "файли {files} уже не чекають на цей коментар; додайте їх ще раз",
        ])
        .replace("{files}", &names.join(", "))
}

/// Why a value or a change of an item is refused; none for what a page never sends.
pub fn unfit(error: &ItemError) -> Option<String> {
    let words = match error {
        ItemError::SummaryEditedMeanwhile => {
            "опис задачі змінили після того, як ви його відкрили; прочитайте його ще раз і тоді змінюйте"
                .to_owned()
        }
        ItemError::NotInList { name, allowed, .. } if allowed.is_empty() => {
            format!("у налаштуваннях проєкту такого переліку немає, тож «{name}» не задати")
        }
        ItemError::NotInList { name, allowed, .. } => format!(
            "«{name}» немає серед дозволених у проєкті: {}",
            allowed.join(", ")
        ),
        ItemError::LinkToItself => "задачу не можна пов’язати з нею самою".to_owned(),
        ItemError::LinkStays => {
            "цей зв’язок лишається: він закрив одну з двох задач, і вона не відкрилася б знову".to_owned()
        }
        ItemError::ClaimedItemCannotBeDropped => {
            "задачу взято; щоб від неї відмовитися, той, у кого вона, має спершу її звільнити".to_owned()
        }
        ItemError::ItemNotOpen { .. } => "задачу вже зроблено або від неї відмовилися".to_owned(),
        ItemError::InvalidStageMove { from, .. } => format!(
            "взята задача переходить лише між роботою, рев’ю та QA, а ця зараз {}",
            standing(*from)
        ),
        ItemError::HoldNotFound { .. } => "цієї затримки в задачі вже немає".to_owned(),
        ItemError::HoldAlreadyMet { item, .. } => format!(
            "задача {item} уже дійшла туди, чого чекала б затримка, тож ця затримка не зникла б ніколи"
        ),
        ItemError::RanksOutOfOrder { .. } => {
            "задачу не поставити на це місце: черга тим часом змінилася; подивіться на неї ще раз"
                .to_owned()
        }
        ItemError::Severity
        | ItemError::ListedName
        | ItemError::Summary
        | ItemError::Note
        | ItemError::Reaction
        | ItemError::FileName
        | ItemError::SendingKey
        | ItemError::FileKind
        | ItemError::Reason
        | ItemError::Evidence
        | ItemError::EvidenceDigest
        | ItemError::Environment
        | ItemError::HoldText
        | ItemError::QaResult
        | ItemError::QaSummary
        | ItemError::Milestone
        | ItemError::LinkKind
        | ItemError::SimilarAnswer
        | ItemError::StageName
        | ItemError::Rank => return rule(&error.to_string()),
        ItemError::StageMismatch { .. }
        | ItemError::EvidenceNotAccepted { .. }
        | ItemError::QaNotAccepted { .. } => return None,
    };
    Some(words)
}

fn standing(stage: Stage) -> &'static str {
    match stage {
        Stage::Open => "вільна",
        Stage::Claimed => "у роботі",
        Stage::InReview => "на рев’ю",
        Stage::ReadyForQa => "у QA",
        Stage::Closed => "закрита",
    }
}
