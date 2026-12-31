//! Why a candidate is not proposed, approved, taken back or published.

use yw_app::utc_text::utc_minute;
use yw_app::{CandidateRefused, ProposalRefusal};
use yw_domain::handle::Handle;
use yw_domain::proposal::{
    CandidateDigest, NotAProposal, ProposalRefused, ProposedCandidate, ProposedPart, Running,
};
use yw_domain::recipient::RecipientName;

pub fn not_done(refused: &CandidateRefused) -> String {
    match refused {
        CandidateRefused::Proposal(refusal) => with_who_may(refusal),
        CandidateRefused::NotAProposal(refused) => unfit(*refused),
        CandidateRefused::UnknownRecipient(unknown) => {
            let quoted = |name: &RecipientName| format!("«{name}»");
            let listed: Vec<String> = unknown.listed.iter().map(quoted).collect();
            format!(
                "у налаштуваннях проєкту немає одержувача «{}»; там є {}",
                unknown.name,
                listed.join(", ")
            )
        }
        CandidateRefused::WrittenOtherwise { name, known } => format!(
            "кандидати цього проєкту йдуть одержувачу «{known}», а «{name}» — це лише інше написання; напишіть «{known}», у налаштуваннях проєкту теж"
        ),
        CandidateRefused::Ambiguous { start, candidates } => {
            let short: Vec<&str> = candidates.iter().map(CandidateDigest::short).collect();
            format!(
                "на {start} починається кілька кандидатів: {}; вкажіть більше символів",
                short.join(", ")
            )
        }
    }
}

fn unfit(refused: NotAProposal) -> String {
    match refused {
        NotAProposal::NoChanges => "у пропозиції немає жодної зміни".to_owned(),
        NotAProposal::NoChecks => {
            "у пропозиції не названо жодної перевірки, яку кандидат пройшов".to_owned()
        }
        NotAProposal::TooManyChanges => format!(
            "змін у пропозиції більше, ніж може бути: {}",
            ProposedCandidate::MOST_CHANGES
        ),
        NotAProposal::TooManyChecks => format!(
            "перевірок у пропозиції більше, ніж може бути: {}",
            ProposedCandidate::MOST_CHECKS
        ),
        NotAProposal::TooManySettings => format!(
            "налаштувань і змінних у програми, що публікує, більше, ніж може бути: {}",
            ProposedCandidate::MOST_SETTINGS
        ),
        NotAProposal::TooMuchByHand => format!(
            "для шляху назад пропозиція називає більше файлів, ніж може бути ({}), або більше ручних дій ({})",
            ProposedCandidate::MOST_FILES,
            ProposedCandidate::MOST_BY_HAND
        ),
        NotAProposal::TooMuchLeftOut => format!(
            "змін попередньої версії, яких немає в кандидаті, у пропозиції більше, ніж може бути: {}",
            ProposedCandidate::MOST_CHANGES
        ),
    }
}

fn with_who_may(refusal: &ProposalRefusal) -> String {
    let reason = unproposed(refusal);
    match refusal.may.as_deref() {
        None => reason,
        Some([]) => format!(
            "{reason}; зараз цього не може ніхто в проєкті: адміністратор має назвати таку людину в налаштуваннях проєкту, у [[recipients]]"
        ),
        Some(may) => {
            let may: Vec<&str> = may.iter().map(Handle::as_str).collect();
            format!("{reason}; хто може: {}", may.join(", "))
        }
    }
}

fn unproposed(refusal: &ProposalRefusal) -> String {
    let who = refusal
        .member
        .as_ref()
        .map_or("інший учасник", Handle::as_str);
    let words = match &refusal.reason {
        ProposalRefused::Differs { parts } => {
            let parts: Vec<&str> = parts.iter().copied().map(part).collect();
            return format!(
                "цього кандидата вже подано, але відрізняється: {}; спершу відкличте ту пропозицію",
                parts.join(", ")
            );
        }
        ProposalRefused::IsApproved { .. } => {
            return format!(
                "цю пропозицію вже схвалено, хто схвалив: {who}; щоб скасувати це, відкличте її"
            );
        }
        ProposalRefused::ApprovalLapsed { .. } => {
            return format!(
                "той, хто схвалив пропозицію ({who}), більше не має на це права, тож потрібне схвалення іншої людини"
            );
        }
        ProposalRefused::RecipientMoved { version, at } => {
            let at = utc_minute(*at);
            let happened = version.as_ref().map_or_else(
                || {
                    format!(
                        "після подання цієї пропозиції публікація іншого кандидата цьому одержувачу не вдалася ({at}), і що там тепер працює, невідомо"
                    )
                },
                |version| {
                    format!(
                        "після подання цієї пропозиції одержувач отримав іншого кандидата: з {at} там працює версія «{version}»"
                    )
                },
            );
            return format!(
                "{happened}; відкличте пропозицію й подайте знову, щоб шлях назад був правильним"
            );
        }
        ProposalRefused::Runs(running) => return runs(running, refusal.candidate.as_ref(), who),
        ProposalRefused::StillAsked { seconds_left } => {
            return format!(
                "програма, якій дозволено публікувати, ще може працювати: щонайбільше {seconds_left} с"
            );
        }
        ProposalRefused::NotAnApprover => {
            "ви не з тих, хто може схвалити те, що йде цьому одержувачу"
        }
        ProposalRefused::OwnProposal => {
            "для цього одержувача потрібна друга людина: хто подав пропозицію, не схвалює її"
        }
        ProposalRefused::NotToWithdraw => {
            "відкликати пропозицію може лише той, хто її подав або може схвалити"
        }
        ProposalRefused::NotAPublisher => "ви не з тих, хто може публікувати цьому одержувачу",
        ProposalRefused::NotApproved => "цю пропозицію ще не схвалено",
        ProposalRefused::AnotherWay => {
            "програма, її налаштування або назви її змінних не ті, які було схвалено; поверніть ті або відкличте пропозицію й подайте знову"
        }
        ProposalRefused::HandLost => "цю публікацію тепер веде інший процес",
        ProposalRefused::WasTaken => "запит на публікацію вже прийнято",
        ProposalRefused::HasBegun => {
            "тим часом публікація почалася; перегляньте пропозицію ще раз, перш ніж кидати публікацію"
        }
        ProposalRefused::HasGoneOn => {
            "тим часом публікація пішла далі; перегляньте пропозицію ще раз, перш ніж кидати публікацію"
        }
        ProposalRefused::NoWords => "публікація вже почалася; напишіть, що про неї відомо",
        ProposalRefused::IsClosed => "цю пропозицію закрито",
    };
    words.to_owned()
}

fn runs(running: &Running, candidate: Option<&CandidateDigest>, who: &str) -> String {
    let which = candidate.map_or_else(
        || "кандидата".to_owned(),
        |one| format!("кандидата {}", one.short()),
    );
    match &running.led_by {
        Some(leader) => format!(
            "цьому одержувачу вже публікують {which}: веде {who}, машина {}, з {}",
            leader.host,
            utc_minute(leader.since)
        ),
        None => format!(
            "цьому одержувачу вже почали публікувати {which}, і чим це скінчилося, невідомо; продовжте ту публікацію, або нехай той, хто може її схвалити, відкличе пропозицію"
        ),
    }
}

const fn part(part: ProposedPart) -> &'static str {
    match part {
        ProposedPart::Candidate => "сам кандидат",
        ProposedPart::Recipient => "одержувач",
        ProposedPart::Base => "основа",
        ProposedPart::Changes => "перелік змін",
        ProposedPart::Commit => "складений коміт",
        ProposedPart::Way => "спосіб публікації",
        ProposedPart::WayBack => "шлях назад",
    }
}
