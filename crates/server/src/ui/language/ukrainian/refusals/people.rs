//! Why a member, the project itself or what a member keeps stays as it is.

use yw_app::error::{Duplicate, SignInRefused};
use yw_app::{MembershipRefused, ProjectRefused, SavedTextRefused};
use yw_domain::invitation::{Invitation, InvitationRefused};
use yw_domain::member::RoleRefused;
use yw_domain::message::AckRefused;
use yw_domain::saved_text::MOST_TEXTS;

pub fn taken(taken: &Duplicate) -> String {
    match taken {
        Duplicate::Project(slug) => format!("проєкт «{slug}» уже є"),
        Duplicate::Handle(handle) => format!("нік {handle} у цьому проєкті вже зайнято"),
        Duplicate::Login(login) => format!(
            "інший учасник цього проєкту вже має в трекері ім’я {login}; одне ім’я належить одному учаснику"
        ),
    }
}

pub fn unacknowledged(refused: AckRefused) -> String {
    match refused {
        AckRefused::NotRequired => "це повідомлення не просить підтвердження",
        AckRefused::NotRecipient => "підтвердити повідомлення може лише той, кому його надіслали",
    }
    .to_owned()
}

pub fn text_not_saved(refused: &SavedTextRefused) -> String {
    match refused {
        SavedTextRefused::NameTaken { name } => {
            format!("заготовка «{name}» у вас уже є; дайте цій іншу назву або змініть ту")
        }
        SavedTextRefused::Full => format!(
            "заготовок у вас уже найбільше, скільки може бути: {MOST_TEXTS}; спершу видаліть якусь"
        ),
    }
}

/// Why the project is as it was; none for what only its operator asks for.
pub fn project_stays(refused: &ProjectRefused) -> Option<String> {
    let words = match refused {
        ProjectRefused::Look(_) => {
            "хтось змінив назву або колір цього проєкту після того, як ви їх прочитали; подивіться, які вони тепер, і змініть знову, якщо ще треба".to_owned()
        }
        ProjectRefused::SlugDiffers { slug } => {
            format!("цей проєкт — «{slug}»; щоб видалити його, введіть саме це")
        }
        ProjectRefused::BeingErased { slug } => {
            format!("проєкт «{slug}» уже стирають, тож залишити його не можна")
        }
        ProjectRefused::LeftToOperator => {
            "проєкти на цьому сервері створює лише його оператор".to_owned()
        }
        ProjectRefused::InUse { .. } => return None,
    };
    Some(words)
}

/// Why the people of the project stay as they are; none for what only its operator asks for.
pub fn membership_stays(refused: &MembershipRefused) -> Option<String> {
    let words = match refused {
        MembershipRefused::Role(role) => match role {
            RoleRefused::Fixed => "інтеграція — не людина, її роль не змінюється".to_owned(),
            RoleRefused::ChangedMeanwhile { .. } => "тим часом роль змінив хтось інший".to_owned(),
            RoleRefused::LastAdmin => {
                "проєкт лишився б без адміністратора; спершу зробіть адміністратором іншого учасника"
                    .to_owned()
            }
        },
        MembershipRefused::Invitation(InvitationRefused::Full) => format!(
            "відкритих запрошень у проєкті щонайбільше {}; спершу відкличте те, що вже нікому не потрібне",
            Invitation::MOST_OPEN
        ),
        MembershipRefused::Invitation(InvitationRefused::MailsLimited) => {
            "за годину поштою вже надіслано стільки запрошень, скільки дозволено проєкту; не вказуйте адреси та передайте посилання людині самі".to_owned()
        }
        MembershipRefused::MailOff => {
            "цей сервер не надсилає пошти; не вказуйте адреси та передайте посилання людині самі"
                .to_owned()
        }
        MembershipRefused::InvitationGone => {
            "за цим посиланням не приєднатися: його вже використали або відкликали, минув його час або бракує його частини; попросіть нове в того, хто його надіслав".to_owned()
        }
        MembershipRefused::OnlyAdmin { .. } => return None,
    };
    Some(words)
}

pub fn not_signed_in(refused: SignInRefused) -> String {
    match refused {
        SignInRefused::TicketGone => {
            "за цим посиланням не ввійти: воно діє один раз і недовго, а новіше може його скасувати; попросіть інше там, де взяли це"
        }
        SignInRefused::SignedInAlready => {
            "у цьому браузері вже ввійшли, і якщо продовжити, той сеанс закінчиться; спершу погодьтеся на це або відкрийте посилання в іншому браузері"
        }
        SignInRefused::SignInAgain => {
            "ви ввійшли надто давно, щоб змінювати, як вам входити; увійдіть ще раз і змініть це протягом 15 хвилин"
        }
        SignInRefused::NoAddress => {
            "у вас немає підтвердженої адреси пошти; спершу вкажіть її та введіть код, який туди надійде"
        }
        SignInRefused::AddressChanged => {
            "ваша адреса пошти тепер інша; погляньте на неї та дозвольте вхід ще раз"
        }
    }
    .to_owned()
}
