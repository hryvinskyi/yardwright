//! The words of a code graph, in the language of the answer. What a graph keeps in words of its own, like the
//! detail of a gap, is told as it was written, in English.

use yw_code_model::answer::ChangeKind;
use yw_code_model::evidence::{StepKind, TestResult};
use yw_code_model::gaps::{GapReason, StopReason};
use yw_code_model::terms::Origin;

use crate::ui::language::Language;

/// What happened to a definition or a file.
pub fn change_words(kind: ChangeKind) -> &'static str {
    let ukrainian = match kind {
        ChangeKind::Added => "додано",
        ChangeKind::Removed => "вилучено",
        ChangeKind::Signature => "змінено сигнатуру",
        ChangeKind::Body => "змінено тіло",
        ChangeKind::Renamed => "перейменовано",
        ChangeKind::Moved => "перенесено",
        ChangeKind::Dependency => "змінено залежність",
        ChangeKind::Configuration => "змінено конфігурацію",
        ChangeKind::Evidence => "змінилися докази",
        ChangeKind::Other => "змінено",
    };
    Language::now().pick(kind.words(), ukrainian)
}

/// A step from a place in the code to the definition that is meant there.
pub fn step_words(step: StepKind) -> &'static str {
    let ukrainian = match step {
        StepKind::SameFile => "оголошено в тому самому файлі",
        StepKind::Import => "імпортовано",
        StepKind::SameModule => "оголошено в тому самому модулі",
        StepKind::Glob => "імпортовано з усім вмістом модуля",
        StepKind::Ambient => "надає сама мова",
        StepKind::Reexport => "передано далі модулем",
        StepKind::Dependency => "із залежності",
        StepKind::Type => "має цей тип",
        StepKind::Result => "повернуто викликом",
        StepKind::Member => "член типу",
        StepKind::Supertype => "успадковано",
        StepKind::Implementation => "з реалізації",
        StepKind::Element => "взято з колекції",
        StepKind::Awaited => "результат очікування",
        StepKind::Narrowed => "звужено перевіркою",
        StepKind::Argument => "задано як аргумент типу",
        StepKind::Bound => "відомо з обмеження типу",
        StepKind::Other => "крок, для якого ця версія не має слів",
    };
    Language::now().pick(step.words(), ukrainian)
}

/// How the type of a step is known.
pub fn origin_words(origin: Origin) -> &'static str {
    let ukrainian = match origin {
        Origin::Declared => "оголошений",
        Origin::Inferred => "виведений",
        Origin::Assumed => "припущений",
    };
    Language::now().pick(origin.words(), ukrainian)
}

/// How a test ended.
pub fn result_words(result: TestResult) -> &'static str {
    let ukrainian = match result {
        TestResult::Passed => "пройшов",
        TestResult::Failed => "не пройшов",
        TestResult::Unknown => "результат невідомий",
    };
    Language::now().pick(result.words(), ukrainian)
}

/// The limit that ended an answer, as it stands after "ended at".
pub fn stop_words(reason: StopReason) -> &'static str {
    let ukrainian = match reason {
        StopReason::Depth => "межі глибини",
        StopReason::Nodes => "межі кількості визначень",
        StopReason::Time => "межі часу",
        StopReason::Size => "межі розміру",
        StopReason::Other => "межі, для якої ця версія не має слів",
    };
    Language::now().pick(reason.words(), ukrainian)
}

/// Why something is not known.
pub fn gap_words(reason: GapReason) -> &'static str {
    let ukrainian = match reason {
        GapReason::UnknownLanguage => "цієї мови не читає жоден адаптер",
        GapReason::GrammarError => "тут текст не вдалося прочитати",
        GapReason::FileTooLarge => "файл завеликий, щоб його прочитати",
        GapReason::TooManyFacts => "у файлі більше, ніж зберігається для одного файлу",
        GapReason::TermTooLarge => "тип завеликий, щоб його простежити",
        GapReason::Conditional => "це є лише за певної умови",
        GapReason::MacroCall => "те, що тут стоїть, приховує макрос",
        GapReason::DynamicName => "назва обчислюється під час виконання",
        GapReason::DynamicRegistration => "це реєструють або замінюють під час виконання",
        GapReason::UnknownReceiver => "невідомий тип об’єкта, до якого тут звертаються",
        GapReason::UnresolvedName => "за цією назвою нічого не знайдено",
        GapReason::MemberNotHere => "код тут не дає цьому типу такого члена",
        GapReason::NotStated => "один із кроків виведено або припущено",
        GapReason::ExternalPackage => "це веде в інший пакет",
        GapReason::SeveralTargets => "підходять кілька оголошень",
        GapReason::TypeCycle => "типи посилаються один на одного по колу",
        GapReason::ConflictingEvidence => "докази називають різні цілі",
        GapReason::NoSemanticIndex => "жодна збірка не зв’язала цього місця",
        GapReason::AdapterMissing => "адаптера немає, або він не дозволений",
        GapReason::AdapterFailed => "адаптер зазнав збою",
        GapReason::AdapterSilent => "адаптер вчасно не відповів",
        GapReason::VersionUnknown => "версії невідомі або різні",
        GapReason::BaseMoved => "код відійшов від бази цих доказів",
        GapReason::NoSnapshot => "немає знімка цієї ревізії",
        GapReason::TextUnavailable => "тексту тут немає",
        GapReason::Restricted => "частина графа для вас закрита",
        GapReason::OperationsUnread => "документ може описувати більше операцій, ніж прочитано",
        GapReason::NamesUnread => "сказане тут про назви незрозуміле",
        GapReason::Other => "чогось не відомо, а слів для причини ця версія не має",
    };
    Language::now().pick(reason.words(), ukrainian)
}
