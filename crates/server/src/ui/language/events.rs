//! What an event did, in the language of the answer, after the name of who did it.

use std::collections::BTreeMap;

use yw_domain::event::{ClaimOwner, EventKind};
use yw_domain::handle::Handle;
use yw_domain::ids::MemberId;
use yw_domain::item::QaResult;
use yw_domain::label::LabelChange;
use yw_domain::member::{PersonRole, Role};

use crate::ui::language::Language;

/// What an event did, with the members it names called by `names`.
pub fn event_words(kind: &EventKind, names: &BTreeMap<MemberId, Handle>) -> String {
    match Language::now() {
        Language::English => kind.words(names),
        Language::Ukrainian => in_ukrainian(kind, names),
    }
}

/// In the present tense, which fits a person of any gender. The history puts `yw` before an event without a
/// doer: such a one says what yw does then, or that it records what happened without it.
fn in_ukrainian(kind: &EventKind, names: &BTreeMap<MemberId, Handle>) -> String {
    let claim_of = |member: &MemberId| {
        names.get(member).map_or_else(
            || "взяту задачу".to_owned(),
            |holder| format!("взяту задачу {holder}"),
        )
    };
    let words = match kind {
        EventKind::ItemCreated(created) => match created.parent {
            Some(parent) => return format!("створює задачу як частину #{parent}"),
            None => "створює задачу",
        },
        EventKind::TakenOver(taken) => return format!("перебирає {}", claim_of(&taken.previous)),
        EventKind::ForceReleased(ended) => {
            return format!("примусово звільняє {}", claim_of(&ended.member));
        }
        EventKind::ReleasedStale(ended) => {
            return format!("звільняє {}, яка замовкла", claim_of(&ended.member));
        }
        EventKind::ClaimPassed(passed) => {
            return match passed.to {
                ClaimOwner::Run => format!("передає взяту задачу прогону {}", passed.run),
                ClaimOwner::Member => {
                    format!("отримує взяту задачу назад від прогону {}", passed.run)
                }
            };
        }
        EventKind::FileAttached(handled) => return format!("додає файл {}", handled.name),
        EventKind::FileRemoved(handled) => return format!("прибирає файл {}", handled.name),
        EventKind::NoteAdded(added) if added.from_tracker => "приносить нотатку з трекера",
        EventKind::NoteAdded(_) => "пише нотатку",
        EventKind::NoteChanged(_) => "змінює нотатку",
        EventKind::NoteRemoved(_) => "видаляє нотатку",
        EventKind::NoteReacted(_) => "реагує на нотатку",
        EventKind::ItemUpdated(_) => "оновлює її з трекера",
        EventKind::ItemChanged(_) => "змінює її поля",
        EventKind::ItemMoved(_) => "пересуває її в черзі",
        EventKind::HoldSet(_) => "ставить затримку",
        EventKind::HoldLifted(_) => "знімає затримку",
        EventKind::Linked(_) => "пов’язує її з іншою задачею",
        EventKind::Unlinked(_) => "прибирає зв’язок з іншою задачею",
        EventKind::ItemDropped(_) => "відкидає її",
        EventKind::StageChanged(moved) if moved.from_tracker => "бере її етап із дошки трекера",
        EventKind::StageChanged(_) => "змінює її етап",
        EventKind::EvidenceGiven(_) => "дає докази",
        EventKind::QaTold(told) => match told.result {
            QaResult::Passed => "записує, що QA пройдено",
            QaResult::Failed => "записує, що QA не пройдено",
            QaResult::Blocked => "записує, що QA заблоковано",
        },
        EventKind::ItemPublished(_) => "публікує її",
        EventKind::LabelChanged(changed) => {
            let label = &changed.label;
            return match &changed.change {
                LabelChange::Created { .. } => format!("створює мітку {label}"),
                LabelChange::Renamed { before } => {
                    format!("перейменовує мітку {before} на {label}")
                }
                LabelChange::Recoloured { before, after } => format!(
                    "змінює колір мітки {label} з {} на {}",
                    before.as_str(),
                    after.as_str()
                ),
                LabelChange::Deleted { items: 0 } => {
                    format!("видаляє мітку {label}, якої не мала жодна задача")
                }
                LabelChange::Deleted { items } => {
                    format!("видаляє мітку {label}, задач із нею: {items}")
                }
            };
        }
        EventKind::ProjectChanged(changed) => {
            let named = changed.name.as_ref().map_or_else(
                || "залишає проєкт без назви".to_owned(),
                |name| format!("називає проєкт {name}"),
            );
            return format!("{named}, колір {}", changed.colour.as_str());
        }
        EventKind::MemberRoleChanged(changed) => {
            let member = names
                .get(&changed.member)
                .map_or("учасника", Handle::as_str);
            return match changed.to {
                PersonRole::Admin => format!("надає роль адміністратора: {member}"),
                PersonRole::Member => format!("забирає роль адміністратора: {member}"),
            };
        }
        EventKind::MemberJoined(joined) => match joined.role {
            Role::Admin => "приєднується до проєкту як адміністратор",
            Role::Member => "приєднується до проєкту",
            Role::Importer => "приєднується до проєкту як інтеграція",
        },
        EventKind::MemberRemoved(_) => "вилучає учасника",
        EventKind::InvitationMade(made) => match made.role {
            PersonRole::Admin => "запрошує до проєкту адміністратора",
            PersonRole::Member => "запрошує до проєкту учасника",
        },
        EventKind::InvitationWithdrawn(_) => "відкликає запрошення",
        EventKind::ProjectEnding(_) => "просить видалити проєкт",
        EventKind::ProjectKept(_) => "зберігає проєкт від видалення",
        EventKind::DependencyAdded(_) => "додає залежність",
        EventKind::DependencyRemoved(_) => "прибирає залежність",
        EventKind::Claimed(_) => "бере її",
        EventKind::Renewed(_) => "продовжує взяту задачу",
        EventKind::Released(_) => "звільняє взяту задачу",
        EventKind::Completed(_) => "завершує її",
        EventKind::CompletedByMerge(_) => "завершує її: pull request злито",
        EventKind::CompletedByClose(_) => "завершує її: трекер її закрив",
        EventKind::ReviewStarted(_) => "починає рев’ю",
        EventKind::ReviewEnded(_) => "закінчує рев’ю",
        EventKind::ItemReopened(_) => "відкриває її знову",
        EventKind::AreasHandedOn(_) => "передає її ділянки далі",
        EventKind::AreasReturned(_) => "звільняє ділянки, яких робота не торкнулася",
        EventKind::Reserved(_) => "резервує ділянки",
        EventKind::Granted(_) => "дає дозвіл на ділянку",
        EventKind::GrantRevoked(_) => "відкликає дозвіл на ділянку",
        EventKind::ThreadStarted(_) => "починає розмову",
        EventKind::ThreadDeleted(_) => "видаляє розмову",
        EventKind::MessagePosted(_) => "пише повідомлення",
        EventKind::Acked(_) => "підтверджує повідомлення",
        EventKind::Escalated(_) => "звертається до арбітра",
        EventKind::SettingsChanged(_) => "змінює налаштування проєкту",
        EventKind::WideClaimed(_) => "бере її з широкою зміною",
        EventKind::WideGrantedByAck(_) => "погоджує широку зміну підтвердженням",
        EventKind::SlotTaken(_) => "займає слот",
        EventKind::SlotRenewed(_) => "продовжує слот",
        EventKind::SlotQueued(_) => "стає в чергу до слота",
        EventKind::SlotLeft(_) => "записує вихід із черги до слота",
        EventKind::SlotOffered(_) => "пропонує зайняти слот",
        EventKind::SlotOfferLapsed(_) => "скасовує пропозицію зайняти слот: її не прийняли вчасно",
        EventKind::SlotReleased(_) => "звільняє слот",
        EventKind::SlotExpired(_) => "звільняє слот: його час вийшов",
        EventKind::SlotForceReleased(_) => "примусово звільняє слот",
        EventKind::SlotStalled(_) => "записує, що робота у слоті замовкла",
        EventKind::SlotResumed(_) => "записує, що робота у слоті знову йде",
        EventKind::SlotStallTakenOver(_) => "перебирає слот, що замовк",
        EventKind::Pruned(_) => "прибирає старі записи",
        EventKind::PrMerged(_) => "записує, що pull request злито",
        EventKind::PrClosed(_) => "записує, що pull request закрито",
        EventKind::PrDropped(_) => "відв’язує pull request",
        EventKind::PrStateReported(_) => "записує, чи pull request зливається без конфлікту",
        EventKind::PrHeadChanged(_) => "записує новий останній коміт pull request",
        EventKind::BranchRecorded(_) => "записує гілку",
        EventKind::FootprintChanged(_) => "записує, які файли тепер змінює гілка",
        EventKind::OverlapFound(_) => "знаходить перетин",
        EventKind::OverlapOrdered(_) => "визначає порядок у перетині",
        EventKind::YieldRequested(_) => "просить поступитися ділянкою",
        EventKind::YieldUnescalated(_) => {
            "не може передати арбітрові прохання поступитися ділянкою"
        }
        EventKind::AreaHandedOver(_) => "передає ділянку",
        EventKind::ClaimNarrowed(_) => "звужує взяту задачу",
        EventKind::WaitWithdrawn(_) => "записує, що на ділянку більше не чекають",
        EventKind::HookReported(_) => "передає звіт інтеграції",
        EventKind::FeedbackGiven(_) => "надсилає відгук",
        EventKind::WorktreeTaken(_) => "займає дерево",
        EventKind::WorktreeReleased(_) => "звільняє дерево",
        EventKind::RunMoved(_) => "просуває прогін",
        EventKind::CandidateMoved(_) => "просуває кандидата",
        EventKind::DocumentChanged(_) => "змінює документ",
    };
    words.to_owned()
}
