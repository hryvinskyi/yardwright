//! The page Now.

pub const TEXTS: &[(&str, &str)] = &[
    (
        "This server runs yw {release} now.",
        "Тепер на цьому сервері працює yw {release}.",
    ),
    ("Hide", "Сховати"),
    ("and {count} more", "і ще {count}"),
    ("Nothing waits for a person", "Ніщо не чекає на людину"),
    ("{claims} by {people}", "{claims}, {people}"),
    ("Answer", "Відповісти"),
    (
        "Messages waiting for your acknowledgement",
        "Повідомлення, які чекають на ваше підтвердження",
    ),
    ("{count} to acknowledge", "підтвердити: {count}"),
    (
        "Notices from yw fold onto their claims and are not counted here.",
        "Сповіщення yw зібрано біля їхніх взятих задач, тут їх не враховано.",
    ),
    (
        "A message to a member reaches the session working on its ticket, and its agent answers when a decision is needed.",
        "Повідомлення учаснику доходить до сеансу, який працює над тікетом, і агент відповідає, коли потрібне рішення.",
    ),
    (
        "A message asking to be acknowledged waits until it is acknowledged in its conversation; reading it is not enough.",
        "Повідомлення, яке просить підтвердження, чекає, доки його не підтвердять у розмові. Прочитати його замало.",
    ),
    ("Open the inbox", "Відкрити вхідні"),
    ("Decide", "Вирішити"),
    ("{ask} {area} for {ticket}", "{ask} {area} для {ticket}"),
    ("asks for", "просить"),
    (
        "yw does not grant these on your behalf.",
        "yw не дає цих дозволів за вас.",
    ),
    (
        "yw leaves a request to you when a revoke of yours stands for that member and area. You may grant it, or answer it in its conversation.",
        "yw лишає запит вам, коли ви раніше відкликали дозвіл цьому учаснику на цю ділянку. Ви можете дати дозвіл або відповісти в розмові.",
    ),
    ("See them", "Переглянути"),
    (
        "for {recipient}: {candidate}",
        "для {recipient}: {candidate}",
    ),
    (
        "Nothing is published without an approval. The page of a candidate shows what is in it, how it was checked and the way back.",
        "Без схвалення нічого не публікують. На сторінці кандидата видно, що в ньому, як його перевірено і який є шлях назад.",
    ),
    ("Open the candidates", "Відкрити кандидатів"),
    ("Arbitrate", "Розсудити"),
    ("raised by yw", "від yw"),
    ("Waiting for {arbiters}.", "Чекає на: {arbiters}."),
    (
        "An arbiter decides it in its conversation; acknowledging the escalation closes it.",
        "Арбітр вирішує її в розмові. Підтвердження звернення її закриває.",
    ),
    ("Overlap", "Перетин"),
    (
        "{ticket} lands first, because {why}",
        "Першою йде {ticket}, бо {why}",
    ),
    (
        "Tied: the order rule cannot tell them apart",
        "Нічия: правило порядку їх не розрізняє",
    ),
    ("and", "і"),
    ("a contract", "контракт"),
    (
        "The second to merge rebases onto the first.",
        "Та, що зливається другою, перебазовується на першу.",
    ),
    ("Release", "Звільнити"),
    (
        "A claim ends when its holder completes or releases it; an admin can force-release one.",
        "Взята задача закінчується, коли той, у кого вона, завершує або звільняє її. Адміністратор може звільнити її примусово.",
    ),
    ("Take over", "Перебрати"),
    (
        "A silent claim holds no area, but its ticket stays taken.",
        "Взята задача, що мовчить, не займає ділянок, але її тікет лишається зайнятим.",
    ),
    (
        "Anyone may take a silent claim over with a reason, which its holder is sent.",
        "Таку задачу може перебрати будь-хто, вказавши причину. Її отримає той, у кого задача була.",
    ),
    ("Narrow", "Звузити"),
    (
        "Its holder gives back the areas the work no longer needs.",
        "Той, у кого задача, повертає ділянки, які роботі вже не потрібні.",
    ),
    ("Check", "Перевірити"),
    ("names {ticket}", "вказує {ticket}"),
    (
        "Overlap notices on such a claim describe that branch.",
        "Сповіщення про перетини такої задачі описують саме цю гілку.",
    ),
    (
        "yw records the branch of the checkout a session works in; a session in a worktree of its own records its own.",
        "yw записує гілку робочої копії, у якій працює сеанс. Сеанс у власному дереві записує свою.",
    ),
    ("Integration", "Інтеграція"),
    (
        "The pull request integration has been silent since {since}",
        "Інтеграція pull requests мовчить від {since}",
    ),
    (
        "While it is silent, a merge completes no claim and pull request statuses go stale.",
        "Поки вона мовчить, злиття не завершує взятих задач, а стан pull requests застаріває.",
    ),
    ("Claims by age", "Взяті задачі за віком"),
    (
        "How long each claim has been held.",
        "Скільки часу кожна задача у роботі.",
    ),
    ("Under a day", "До доби"),
    ("1–7 days", "1–7 днів"),
    ("1–2 weeks", "1–2 тижні"),
    ("2–3 weeks", "2–3 тижні"),
    ("Over 3 weeks", "Понад 3 тижні"),
    (
        "{ticket}: {title}, {doing}, held {ago}",
        "{ticket}: {title}, {doing}, зайнято {ago}",
    ),
    ("its ticket is finished", "її тікет завершено"),
    ("Today", "Сьогодні"),
    ("{who} claimed {ticket}", "{who} бере {ticket}"),
    ("{who} finished {ticket}", "{who} завершує {ticket}"),
    ("Nothing yet today.", "Сьогодні ще нічого."),
];
