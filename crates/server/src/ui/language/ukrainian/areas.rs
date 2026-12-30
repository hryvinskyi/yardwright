//! The page Areas.

pub const TEXTS: &[(&str, &str)] = &[
    ("{held} of {total} held", "зайнято {held} із {total}"),
    (
        "{held} held · {free} free",
        "зайнято {held} · вільно {free}",
    ),
    ("{count} free", "{count} вільних"),
    ("Find an area", "Знайти ділянку"),
    (
        "held for a finished ticket",
        "зайнято для завершеного тікета",
    ),
    ("held over a week", "зайнято понад тиждень"),
    (
        "The project declares no areas.",
        "Проєкт не оголошує жодної ділянки.",
    ),
    ("No area matches.", "Жодна ділянка не підходить."),
    (
        "Pick an area to see who holds it, for which tickets, and which tickets wait for it.",
        "Виберіть ділянку, щоб побачити, хто її займає, для яких тікетів і які тікети на неї чекають.",
    ),
    (
        "The project declares no such area.",
        "Проєкт не оголошує такої ділянки.",
    ),
    ("Area", "Ділянка"),
    ("Area {area}", "Ділянка {area}"),
    ("Held [an area]", "Зайнята"),
    ("Free [an area]", "Вільна"),
    ("{area} is free to claim", "{area}: можна брати"),
    ("{holder} holds {area}", "{holder} займає {area}"),
    ("Paths", "Шляхи"),
    ("Depends on", "Залежить від"),
    ("Held for", "Для чого зайнята"),
    ("held {ago}", "зайнято {ago}"),
    ("See the claim", "До взятої задачі"),
    (
        "Tickets that will probably touch it",
        "Тікети, які її ймовірно зачеплять",
    ),
    (
        "No open ticket names it.",
        "Жоден відкритий тікет її не вказує.",
    ),
    (
        "See all {count} in the queue",
        "Переглянути всі {count} у черзі",
    ),
];
