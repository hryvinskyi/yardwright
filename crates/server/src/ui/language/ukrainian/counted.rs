//! Texts with an amount: for one, for a few and for many.

pub const TEXTS: &[(&str, [&str; 3])] = &[
    // Now
    (
        "{count} things wait for a look",
        [
            "{count} справа чекає на погляд",
            "{count} справи чекають на погляд",
            "{count} справ чекають на погляд",
        ],
    ),
    (
        "{count} claims",
        [
            "{count} взята задача",
            "{count} взяті задачі",
            "{count} взятих задач",
        ],
    ),
    (
        "{count} people",
        ["{count} людина", "{count} людини", "{count} людей"],
    ),
    (
        "{count} tickets ready",
        [
            "{count} тікет готовий",
            "{count} тікети готові",
            "{count} тікетів готові",
        ],
    ),
    (
        "{count} areas",
        ["{count} ділянка", "{count} ділянки", "{count} ділянок"],
    ),
    (
        "{count} files",
        ["{count} файл", "{count} файли", "{count} файлів"],
    ),
    (
        "{count} conversations wait for your acknowledgement",
        [
            "{count} розмова чекає на ваше підтвердження",
            "{count} розмови чекають на ваше підтвердження",
            "{count} розмов чекають на ваше підтвердження",
        ],
    ),
    (
        "{count} conversations from people are unread",
        [
            "{count} непрочитана розмова від людей",
            "{count} непрочитані розмови від людей",
            "{count} непрочитаних розмов від людей",
        ],
    ),
    (
        "{count} grant requests are left to you",
        [
            "{count} запит на дозвіл лишився вам",
            "{count} запити на дозвіл лишилися вам",
            "{count} запитів на дозвіл лишилися вам",
        ],
    ),
    (
        "{count} disagreements wait for an arbiter",
        [
            "{count} незгода чекає на арбітра",
            "{count} незгоди чекають на арбітра",
            "{count} незгод чекають на арбітра",
        ],
    ),
    (
        "{count} candidates wait for your approval",
        [
            "{count} кандидат чекає на ваше схвалення",
            "{count} кандидати чекають на ваше схвалення",
            "{count} кандидатів чекають на ваше схвалення",
        ],
    ),
    (
        "{count} pairs of claims touch the same code",
        [
            "{count} пара взятих задач зачіпає той самий код",
            "{count} пари взятих задач зачіпають той самий код",
            "{count} пар взятих задач зачіпають той самий код",
        ],
    ),
    (
        "{count} claims hold tickets that are already finished",
        [
            "{count} взята задача тримає вже завершений тікет",
            "{count} взяті задачі тримають уже завершені тікети",
            "{count} взятих задач тримають уже завершені тікети",
        ],
    ),
    (
        "They hold {count} areas.",
        [
            "Займають {count} ділянку.",
            "Займають {count} ділянки.",
            "Займають {count} ділянок.",
        ],
    ),
    (
        "{count} claims went silent, the longest {ago} ago",
        [
            "{count} взята задача мовчить, найдовше: {ago}",
            "{count} взяті задачі мовчать, найдовше: {ago}",
            "{count} взятих задач мовчать, найдовше: {ago}",
        ],
    ),
    (
        "{count} claims have been held for more than a week",
        [
            "{count} задачу взято понад тиждень тому",
            "{count} задачі взято понад тиждень тому",
            "{count} задач взято понад тиждень тому",
        ],
    ),
    (
        "Together they hold {count} areas.",
        [
            "Разом займають {count} ділянку.",
            "Разом займають {count} ділянки.",
            "Разом займають {count} ділянок.",
        ],
    ),
    (
        "{count} claims record branches named after another ticket",
        [
            "{count} взята задача записала гілку з номером іншого тікета",
            "{count} взяті задачі записали гілки з номерами інших тікетів",
            "{count} взятих задач записали гілки з номерами інших тікетів",
        ],
    ),
    // Claims
    (
        "{count} areas held",
        [
            "зайнято {count} ділянку",
            "зайнято {count} ділянки",
            "зайнято {count} ділянок",
        ],
    ),
    (
        "and {count} more files",
        [
            "і ще {count} файл",
            "і ще {count} файли",
            "і ще {count} файлів",
        ],
    ),
    (
        "{count} tickets",
        ["{count} тікет", "{count} тікети", "{count} тікетів"],
    ),
    (
        "The claim still holds {count} areas.",
        [
            "Взята задача досі займає {count} ділянку.",
            "Взята задача досі займає {count} ділянки.",
            "Взята задача досі займає {count} ділянок.",
        ],
    ),
    (
        "Held for {count} days.",
        [
            "Взято {count} день тому.",
            "Взято {count} дні тому.",
            "Взято {count} днів тому.",
        ],
    ),
    (
        "Its {count} areas stay taken while it waits.",
        [
            "Поки вона чекає, {count} ділянка лишається зайнятою.",
            "Поки вона чекає, {count} ділянки лишаються зайнятими.",
            "Поки вона чекає, {count} ділянок лишаються зайнятими.",
        ],
    ),
    (
        "{count} tickets will touch it",
        [
            "її зачепить {count} тікет",
            "її зачеплять {count} тікети",
            "її зачеплять {count} тікетів",
        ],
    ),
    (
        "{count} notices from yw, {unread} unread",
        [
            "{count} сповіщення від yw, непрочитаних: {unread}",
            "{count} сповіщення від yw, непрочитаних: {unread}",
            "{count} сповіщень від yw, непрочитаних: {unread}",
        ],
    ),
    // Queue and Areas
    (
        "{count} reasons",
        ["{count} причина", "{count} причини", "{count} причин"],
    ),
    (
        "{count} free",
        ["{count} вільна", "{count} вільні", "{count} вільних"],
    ),
    (
        "{area} is held by {count} claims",
        [
            "{area}: займає {count} взята задача",
            "{area}: займають {count} взяті задачі",
            "{area}: займають {count} взятих задач",
        ],
    ),
    // Inbox, Search and Item
    (
        "{count} messages",
        [
            "{count} повідомлення",
            "{count} повідомлення",
            "{count} повідомлень",
        ],
    ),
    (
        "{count} notices",
        [
            "{count} сповіщення",
            "{count} сповіщення",
            "{count} сповіщень",
        ],
    ),
    (
        "{count} messages wait for yours",
        [
            "{count} повідомлення чекає на ваше підтвердження",
            "{count} повідомлення чекають на ваше підтвердження",
            "{count} повідомлень чекають на ваше підтвердження",
        ],
    ),
    (
        "merged · moved the base under {count} claims",
        [
            "злито · змінило базу {count} взятої задачі",
            "злито · змінило базу {count} взятих задач",
            "злито · змінило базу {count} взятих задач",
        ],
    ),
    (
        "changes {count} files",
        [
            "змінює {count} файл",
            "змінює {count} файли",
            "змінює {count} файлів",
        ],
    ),
    (
        "{count} bytes in all",
        [
            "усього {count} байт",
            "усього {count} байти",
            "усього {count} байтів",
        ],
    ),
    (
        "{count} older notes not shown.",
        [
            "Не показано {count} старішу нотатку.",
            "Не показано {count} старіші нотатки.",
            "Не показано {count} старіших нотаток.",
        ],
    ),
    // Candidates
    (
        "{count} changes",
        ["{count} зміна", "{count} зміни", "{count} змін"],
    ),
    (
        "adds {count} commits",
        [
            "додає {count} коміт",
            "додає {count} коміти",
            "додає {count} комітів",
        ],
    ),
];
