//! The page Queue.

pub const TEXTS: &[(&str, &str)] = &[
    (
        "{ready} ready · {waiting} not ready",
        "готові: {ready} · не готові: {waiting}",
    ),
    ("Ready [tickets]", "Готові"),
    ("Not ready [tickets]", "Не готові"),
    ("Ready [a ticket]", "Готовий"),
    ("Not ready [a ticket]", "Не готовий"),
    ("ready", "готовий"),
    (
        "waiting for the claim on {ticket}",
        "чекають на взяту задачу {ticket}",
    ),
    ("touching {area}", "зачіпають {area}"),
    ("every ticket", "усі тікети"),
    (
        "Title, number, area, holder",
        "Назва, номер, ділянка, у кого",
    ),
    ("Filter the queue", "Фільтрувати чергу"),
    ("on hold: {reasons}", "відкладено: {reasons}"),
    ("waits for {tickets}", "чекає на {tickets}"),
    (
        "{area} is held by {holder} for {ticket}",
        "{area} займає {holder} для {ticket}",
    ),
    ("no areas named", "ділянок не вказано"),
    ("was held by {holder}", "раніше у {holder}"),
    ("Show all {count}", "Показати всі {count}"),
    ("No ticket matches.", "Жоден тікет не підходить."),
    (
        "Pick a ticket to see which areas it will touch, who holds them and how to claim it.",
        "Виберіть тікет, щоб побачити, які ділянки він зачепить, хто їх займає і як його взяти.",
    ),
    (
        "That ticket is not in the queue.",
        "Цього тікета в черзі немає.",
    ),
    ("See its claim", "Переглянути його взяту задачу"),
    ("Ticket {ticket}", "Тікет {ticket}"),
    ("Was held by", "Раніше у кого"),
    (
        "a silent claim, open to a take-over",
        "взята задача мовчить, її можна перебрати",
    ),
    ("Why it waits", "Чому чекає"),
    (
        "Areas it will probably touch",
        "Ділянки, які він імовірно зачепить",
    ),
    (
        "The tracker names no area for it.",
        "Трекер не вказує для нього ділянок.",
    ),
    ("held by {holders}", "займає {holders}"),
    ("{holder} for {ticket}", "{holder} для {ticket}"),
    ("To pick it up", "Щоб його взяти"),
];
