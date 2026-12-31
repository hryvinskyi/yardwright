//! Why nothing was asked of a machine, and why nothing was said to a run.

use yw_app::error::RunWordsRefused;
use yw_app::{RunOrderRefused, WordPictureRefused};
use yw_domain::item::SendingKey;
use yw_domain::review::PrRef;
use yw_domain::run::marks::MarksRefused;
use yw_domain::run::sessions::SessionNumber;
use yw_domain::run::turns::RunTurns;
use yw_domain::run::words::WordPictures;
use yw_domain::session::HostName;

use crate::ui::language::Amount;

const LISTEN: &str = "yw run listen";

/// Why a machine was not asked; none for what only the machine itself hears.
pub fn not_asked(refused: &RunOrderRefused) -> Option<String> {
    let words = match refused {
        RunOrderRefused::NobodyListens { host: Some(host) } => {
            format!("машина {host} зараз не слухає; запустіть там {LISTEN} і попросіть ще раз")
        }
        RunOrderRefused::NobodyListens { host: None } => format!(
            "жодна ваша машина зараз цього не слухає; запустіть на ній {LISTEN} і попросіть ще раз"
        ),
        RunOrderRefused::SetupUnsupported { host } => {
            too_old(host, "показувати чи змінювати, як там працюють прогони")
        }
        RunOrderRefused::FilesUnsupported { host } => too_old(host, "називати файли"),
        RunOrderRefused::StartsUnsupported { host } => too_old(host, "це робити"),
        RunOrderRefused::EndUnsupported { host } => format!(
            "на машині {host} yw застарий, щоб припинити слухати на прохання звідси; натисніть Ctrl-C там, де працює {LISTEN}"
        ),
        RunOrderRefused::CandidatesUnsupported { host } => {
            too_old(host, "показувати, перевіряти чи публікувати кандидатів")
        }
        RunOrderRefused::ProfileUnknown { host, profile } => {
            format!("на машині {host} немає профілю агента {profile}, тож прогін не розпочато")
        }
        RunOrderRefused::PipelineUnknown { host, pipeline } => format!(
            "на машині {host} немає пайплайна {pipeline}, за яким міг би йти прогін, тож його не розпочато"
        ),
        RunOrderRefused::Open { host, pull } => format!(
            "машина {host} ще не виконала того, про що ви просили {}; заберіть прохання або дочекайтеся, доки вона це зробить",
            pull.as_ref().map_or_else(|| "тут".to_owned(), |pull| format!("у {pull}"))
        ),
        RunOrderRefused::RunOver { run } => {
            format!("прогін {run} уже закінчився, тож немає чого зупиняти чи продовжувати")
        }
        RunOrderRefused::NotWaiting { run } => {
            format!("pull request прогону {run} зараз не чекає на вас, тож ні про що не попрошено")
        }
        RunOrderRefused::NotOver { run } => format!(
            "прогін {run} ще не закінчився, тож його роботу не видалено; злийте чи закрийте його pull request, а коли його немає, зупиніть прогін"
        ),
        RunOrderRefused::PullOpen { run, pull } => format!(
            "{pull} прогону {run} відкритий, тож роботу прогону не видалено; спершу злийте або закрийте його"
        ),
        RunOrderRefused::Taken { host } => {
            format!("машина {host} це вже виконує, тож забрати прохання не можна")
        }
        RunOrderRefused::Held { holder } => {
            format!("задачу вже взято, у кого вона: {holder}, тож прогін не розпочато")
        }
        RunOrderRefused::OwnClaim => {
            "ця задача у вас самих, тож прогін не розпочато; спершу звільніть її".to_owned()
        }
        RunOrderRefused::InReview { pull } => format!(
            "ця задача у вас самих, а {pull} на рев’ю, тож ще одного прогону не розпочато; продовжіть прогоном цей pull request або спершу звільніть задачу"
        ),
        RunOrderRefused::AtWork { run, host } => format!(
            "ваш прогін {run}{} уже працює над цією задачею, тож іншого не розпочато",
            on(host.as_ref())
        ),
        RunOrderRefused::WorksThere { run, host, pull } => format!(
            "ваш прогін {run}{} працює в {pull}, тож інший прогін там не продовжить",
            on(host.as_ref())
        ),
        RunOrderRefused::WaitsThere { run, host, pull } => waits_there(run, host.as_ref(), pull),
        RunOrderRefused::Changed => {
            "задачу змінили після того, як ви її прочитали, тож прогін не розпочато; подивіться на неї та попросіть ще раз".to_owned()
        }
        RunOrderRefused::Gone | RunOrderRefused::Key => return None,
    };
    Some(words)
}

fn too_old(host: &HostName, what: &str) -> String {
    format!("на машині {host} yw застарий, щоб {what}; оновіть його там і знову запустіть {LISTEN}")
}

fn on(host: Option<&HostName>) -> String {
    host.map(|host| format!(" на {host}")).unwrap_or_default()
}

fn waits_there(run: &impl std::fmt::Display, host: Option<&HostName>, pull: &PrRef) -> String {
    format!(
        "{pull} вашого прогону {run}{} чекає на вас, тож інший прогін там не продовжить; продовжіть той, що є",
        on(host)
    )
}

pub fn unsaid(refused: &RunWordsRefused) -> String {
    match refused {
        RunWordsRefused::Over { run } => {
            format!("прогін {run} закінчився, тож його агент цього не почує")
        }
        RunWordsRefused::Asks { run } => {
            format!("агент прогону {run} чекає на відповідь на свої запитання; відповідайте на них")
        }
        RunWordsRefused::Others { run } => format!(
            "прогін {run} ще не почув того, що ви сказали раніше; змініть чи заберіть це або дочекайтеся, доки він почує"
        ),
        RunWordsRefused::Taken { run } => {
            format!("прогін {run} це вже почув, тож змінити сказане не можна; скажіть щось іще")
        }
        RunWordsRefused::NotUnderstood { run } => format!(
            "прогін {run} веде yw, який не сказав, що вміє те, про що ви просите: нову сесію, іншого агента, рев’ю чи повернення назад; дочекайтеся, доки запрацює агент, оновіть yw на машині прогону або скажіть це без такого прохання"
        ),
        RunWordsRefused::NotWaiting { run } => format!(
            "pull request прогону {run} зараз не чекає на вас, тож рев’ю ще ніхто не робить; попросіть про нього, коли він чекатиме"
        ),
        RunWordsRefused::TooManySessions { run } => format!(
            "сесій у прогоні {run} уже найбільше, скільки може бути: {}; скажіть це без прохання про нову",
            SessionNumber::MAX
        ),
        RunWordsRefused::TurnUnknown { run } => format!(
            "прогін {run} може повернутися лише до одного зі своїх останніх ходів чи повернень (їх {}), а такого серед них немає; виберіть інше місце або скажіть це без повернення",
            RunTurns::MAX
        ),
        RunWordsRefused::FilesMoved { run } => format!(
            "відтоді в гілку прогону {run} потрапила чужа робота або її базову гілку переписали, і повернення файлів усе це скасувало б; поверніться без файлів"
        ),
    }
}

pub fn unmarked(refused: MarksRefused) -> String {
    match refused {
        MarksRefused::NotOver => "прогін триває, а в архів переносять лише закінчений",
        MarksRefused::UnknownSession => "сесії з таким номером у прогоні немає",
    }
    .to_owned()
}

pub fn no_picture(refused: &WordPictureRefused) -> String {
    match refused {
        WordPictureRefused::TooMany => format!(
            "ваших зображень у прогоні вже найбільше, скільки може бути: {}",
            WordPictures::MOST_OF_RUN
        ),
        WordPictureRefused::NotAPicture => {
            "надіслано не зображення PNG, JPEG, GIF чи WebP, хоч би що казала назва".to_owned()
        }
        WordPictureRefused::Gone { pictures } => {
            let keys: Vec<&str> = pictures.iter().map(SendingKey::as_str).collect();
            keys.len()
                .in_ukrainian([
                    "зображення {keys} не може піти з цими словами: його прибрали або вже надіслали з іншими; додайте його ще раз",
                    "зображення {keys} не можуть піти з цими словами: їх прибрали або вже надіслали з іншими; додайте їх ще раз",
                    "зображення {keys} не можуть піти з цими словами: їх прибрали або вже надіслали з іншими; додайте їх ще раз",
                ])
                .replace("{keys}", &keys.join(", "))
        }
    }
}
