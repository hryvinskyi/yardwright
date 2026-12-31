//! The rules of what a person types into the pages, in Ukrainian, each by the error that says it in English.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use yw_domain::handle::HandleError;
use yw_domain::item::{ItemError, PriorityError, TitleError};
use yw_domain::label::LabelNameError;
use yw_domain::member::DisplayNameError;
use yw_domain::message::{BodyError, SubjectError};
use yw_domain::notify::AddressError;
use yw_domain::project::{ProjectNameError, ProjectSlugError};
use yw_domain::proposal::NotProposalWords;
use yw_domain::radar::{BranchName, BranchNameError};
use yw_domain::review::PrRefError;
use yw_domain::run::agents::{AgentWordError, ProfileNameError, Profiles};
use yw_domain::run::marks::{RunNameError, RunNoteError};
use yw_domain::run::pipeline::PipelineNameError;
use yw_domain::run::setup::{
    BranchPrefix, BranchPrefixError, ProgramIdError, SetupError, TemplateText, TemplateTextError,
};
use yw_domain::run::start_point::NewBranchNameError;
use yw_domain::run::words::{RunWordsError, WordPictures, WordPicturesError};
use yw_domain::saved_text::{SavedWordsError, TextNameError};

static RULES: LazyLock<BTreeMap<String, String>> = LazyLock::new(|| {
    BTreeMap::from([
        (TitleError::Malformed.to_string(), "назва — від 1 до 200 символів, без керівних".to_owned()),
        (
            ItemError::Summary.to_string(),
            "опис — щонайбільше 8000 символів, без керівних, крім нових рядків і табуляції".to_owned(),
        ),
        (
            ItemError::Note.to_string(),
            "коментар — від 1 до 2000 символів, без керівних, крім нових рядків і табуляції".to_owned(),
        ),
        (
            ItemError::FileName.to_string(),
            "назва файлу — від 1 до 200 байтів, без шляху, керівних і невидимих символів".to_owned(),
        ),
        (
            ItemError::Reason.to_string(),
            "причина — один рядок від 1 до 300 символів".to_owned(),
        ),
        (
            ItemError::HoldText.to_string(),
            "причина затримки — один рядок від 1 до 200 символів".to_owned(),
        ),
        (
            PriorityError::OutOfRange.to_string(),
            "пріоритет — ціле число від 0 (найшвидше) до 4".to_owned(),
        ),
        (
            LabelNameError.to_string(),
            "назва мітки — від 1 до 40 літер, цифр, пробілів і знаків - _ . / :, починається з літери чи цифри і не може бути словом none".to_owned(),
        ),
        (
            TextNameError.to_string(),
            "назва заготовки — від 1 до 40 літер, цифр і знаків - та _, без пробілів".to_owned(),
        ),
        (
            SavedWordsError.to_string(),
            "заготовка — від 1 до 8000 символів, без керівних, крім нових рядків і табуляції".to_owned(),
        ),
        (
            NotProposalWords.to_string(),
            "слова до пропозиції — від 1 до 2000 символів, без керівних, крім нових рядків і табуляції".to_owned(),
        ),
        (
            SubjectError::Malformed.to_string(),
            "тема — від 1 до 200 символів, без керівних".to_owned(),
        ),
        (BodyError::Empty.to_string(), "повідомлення порожнє".to_owned()),
        (
            BodyError::TooLong.to_string(),
            "повідомлення довше за 16384 байти".to_owned(),
        ),
        (
            BodyError::Nul.to_string(),
            "у повідомленні є символ NUL".to_owned(),
        ),
        (
            HandleError::Malformed.to_string(),
            "нік — від 1 до 32 малих латинських літер, цифр і дефісів, починається з літери чи цифри".to_owned(),
        ),
        (
            DisplayNameError::Malformed.to_string(),
            "ім’я — від 1 до 100 символів, без керівних".to_owned(),
        ),
        (
            ProjectSlugError::Malformed.to_string(),
            "коротка назва проєкту — від 1 до 32 малих латинських літер, цифр і дефісів, починається з літери чи цифри".to_owned(),
        ),
        (
            ProjectNameError.to_string(),
            "назва проєкту — від 1 до 60 символів в один рядок, без прихованих".to_owned(),
        ),
        (
            PrRefError::Malformed.to_string(),
            "pull request пишуть як <власник>/<назва>#<номер>, наприклад acme/widgets#42".to_owned(),
        ),
        (
            RunNameError.to_string(),
            "назва прогону чи сесії — один рядок від 1 до 80 символів, без невидимих".to_owned(),
        ),
        (
            RunNoteError.to_string(),
            "нотатка про прогін — від 1 до 4000 символів, без керівних, крім нових рядків і табуляції".to_owned(),
        ),
        (
            RunWordsError.to_string(),
            "слова для прогону — від 1 до 8000 символів, без керівних, крім нових рядків і табуляції".to_owned(),
        ),
        (
            WordPicturesError.to_string(),
            format!(
                "зі словами для прогону йде щонайбільше {} зображень, кожне один раз, і жодних інших файлів",
                WordPictures::MOST
            ),
        ),
        (
            AddressError::EmailTooLong.to_string(),
            "адреса пошти — щонайбільше 254 символи".to_owned(),
        ),
        (
            AddressError::EmailAt.to_string(),
            "в адресі пошти рівно один знак @".to_owned(),
        ),
        (
            AddressError::EmailLocalPart.to_string(),
            "частина адреси пошти перед @ — від 1 до 64 символів".to_owned(),
        ),
        (
            AddressError::EmailDomain.to_string(),
            "частина адреси пошти після @ — домен із крапкою, без порожніх частин, як-от example.com".to_owned(),
        ),
        (
            AddressError::EmailCharacter.to_string(),
            "в адресі пошти немає пробілів, керівних символів і знаків < > ( ) , ; : \" [ ] \\".to_owned(),
        ),
        (
            NewBranchNameError::Hidden.to_string(),
            "у назві нової гілки немає символів, які приховані або перевертають текст".to_owned(),
        ),
        (
            ProgramIdError.to_string(),
            "назва програми — від 1 до 40 малих латинських літер, цифр і знаків - та _".to_owned(),
        ),
        (
            AgentWordError.to_string(),
            "тут від 1 до 200 латинських літер, цифр і знаків - . _ / :, перша — літера чи цифра".to_owned(),
        ),
        (
            ProfileNameError.to_string(),
            "назва профілю — від 1 до 40 малих латинських літер, цифр і знаків - та _, починається з літери чи цифри".to_owned(),
        ),
        (
            PipelineNameError.to_string(),
            "назва пайплайна чи його кроку — від 1 до 40 малих латинських літер, цифр і дефісів, починається з літери чи цифри".to_owned(),
        ),
        (
            BranchPrefixError.to_string(),
            format!(
                "початок назви гілок — від 1 до {} символів, з яких може починатися гілка git, без / у кінці",
                BranchPrefix::MAX_BYTES
            ),
        ),
        (
            TemplateTextError.to_string(),
            format!(
                "шаблон — від 1 до {} байтів тексту, без керівних символів, крім нових рядків і табуляції",
                TemplateText::MAX_BYTES
            ),
        ),
        (
            SetupError::NothingToKeep.to_string(),
            "новий профіль не має агента, якого можна залишити".to_owned(),
        ),
        (
            SetupError::EmptyProfile.to_string(),
            "профіль називає агента хоча б для однієї з двох ролей".to_owned(),
        ),
        (
            SetupError::NameTaken.to_string(),
            "таку назву вже має інший профіль".to_owned(),
        ),
        (
            SetupError::TooManyProfiles.to_string(),
            format!("профілів може бути щонайбільше {}", Profiles::MAX),
        ),
        (
            SetupError::Undescribed.to_string(),
            "шаблон заповнює опис роботи, а його вимкнено".to_owned(),
        ),
    ])
});

/// Where a sentence quotes what was typed.
const TYPED: &str = "{}";

/// The rules whose sentence quotes what was typed, with [`TYPED`] in its place.
static QUOTING: LazyLock<Vec<(String, &'static str)>> = LazyLock::new(|| {
    let mut rules = vec![(
        BranchNameError::Malformed(TYPED.to_owned()).to_string(),
        "«{}» — не назва гілки, яку прийме git",
    )];
    rules.extend(BranchName::parse(TYPED).into_iter().flat_map(|typed| {
        [
            (
                BranchNameError::ReadOtherwise(typed.clone()).to_string(),
                "«{}» — не назва гілки: HEAD, повну назву коміту й те, що починається з refs/, git читає інакше",
            ),
            (
                NewBranchNameError::ReadOtherwise(typed).to_string(),
                "«{}» — не назва для нової гілки: HEAD, повну назву коміту й те, що починається з refs/ чи +, git читає інакше",
            ),
        ]
    }));
    rules
});

/// The rule that the English sentence states; none for one that no field of a page breaks.
pub fn rule(english: &str) -> Option<String> {
    let quoting = || {
        QUOTING.iter().find_map(|(sentence, ukrainian)| {
            let (before, after) = sentence.split_once(TYPED)?;
            let typed = english.strip_prefix(before)?.strip_suffix(after)?;
            Some(ukrainian.replace(TYPED, typed))
        })
    };
    RULES.get(english).cloned().or_else(quoting)
}
