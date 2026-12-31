//! The page Claims.

pub const TEXTS: &[(&str, &str)] = &[
    ("Filter", "Фільтр"),
    ("Working", "У роботі"),
    ("Silent [claims]", "Мовчать"),
    ("Silent [a claim]", "Мовчить"),
    ("Silent {ago}", "Мовчить {ago}"),
    ("silent {ago}", "мовчить {ago}"),
    ("Held over a week", "Взяті понад тиждень"),
    ("Ticket finished", "Тікет завершено"),
    ("Other ticket's branch", "Гілка іншого тікета"),
    ("other ticket's branch", "гілка іншого тікета"),
    ("All", "Усі"),
    (
        "Title, number, area, branch, pull request",
        "Назва, номер, ділянка, гілка, PR",
    ),
    ("Filter claims", "Фільтрувати взяті задачі"),
    ("Claimed {time} UTC", "Взято {time} UTC"),
    ("No claim matches.", "Жодна взята задача не підходить."),
    (
        "Pick a claim to see its ticket, pull request, branch, areas and conversations.",
        "Виберіть взяту задачу, щоб побачити її тікет, pull request, гілку, ділянки й розмови.",
    ),
    (
        "That claim is not open any more.",
        "Ця взята задача вже не відкрита.",
    ),
    ("See the queue", "Переглянути чергу"),
    ("Claim {ticket}", "Взята задача {ticket}"),
    ("The ticket is finished.", "Тікет завершено."),
    (
        "It keeps {tickets} out of the queue.",
        "Через неї до черги не потрапляє {tickets}.",
    ),
    ("No sign of life for {ago}.", "Без ознак життя вже {ago}."),
    (
        "A silent claim can be taken over. {holder} is sent the reason you write. The reason is optional: without one, yw tells {holder} how long the claim showed no sign of work.",
        "Задачу, що мовчить, можна перебрати. {holder} отримає причину, яку ви напишете. Причина необов’язкова: без неї yw повідомить, скільки часу не було ознак роботи. Адресат: {holder}.",
    ),
    ("Reason", "Причина"),
    ("Take over the claim", "Перебрати задачу"),
    (
        "It holds no area, only the ticket.",
        "Вона не займає ділянок, лише тікет.",
    ),
    (
        "This branch is named after ticket {ticket}.",
        "Цю гілку названо за тікетом {ticket}.",
    ),
    (
        "yw records the branch of the checkout a session works in, and several sessions can share one. Overlap notices on this claim describe that branch.",
        "yw записує гілку робочої копії, у якій працює сеанс, а одну копію можуть ділити кілька сеансів. Сповіщення про перетини цієї задачі описують саме ту гілку.",
    ),
    ("Holder", "У кого"),
    ("you", "ви"),
    ("priority {priority}", "пріоритет {priority}"),
    ("Claimed", "Взято"),
    ("Last seen", "Востаннє видно"),
    ("Pull request", "Pull request"),
    ("none recorded", "не записано"),
    ("Branch", "Гілка"),
    ("Kind", "Вид"),
    ("Debt", "Борг"),
    ("Wide", "Широка зміна"),
    ("{holder} agreed", "{holder} погоджується"),
    (
        "acknowledged by yw for {holder}, because {why}",
        "yw підтверджує замість {holder}, бо {why}",
    ),
    ("waits for {holder}", "чекає на {holder}"),
    (
        "It holds no area, so it is in nobody's way.",
        "Вона не займає ділянок, тож нікому не заважає.",
    ),
    ("no ticket waits", "жоден тікет не чекає"),
    (
        "waiting for {holder}'s debt work",
        "чекає на роботу з боргом від {holder}",
    ),
    (
        "waiting for another member's debt work",
        "чекає на роботу з боргом від іншого учасника",
    ),
    ("Overlaps", "Перетини"),
    (
        "Meets at a published contract with {claim}",
        "Сходиться на опублікованому контракті з {claim}",
    ),
    (
        "Changes the same files as {claim}",
        "Змінює ті самі файли, що й {claim}",
    ),
    ("Base moved", "База змінилася"),
    (
        "Rebase onto the base branch.",
        "Перебазуйте на базову гілку.",
    ),
    (
        "Nothing was written about it.",
        "Про неї нічого не написано.",
    ),
];
