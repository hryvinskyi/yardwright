//! The pages of somebody who is not signed in.

pub const TEXTS: &[(&str, &str)] = &[
    (
        "That token wasn't recognised; check it was copied in full and try again.",
        "Такого токена немає. Перевірте, чи його скопійовано повністю, і спробуйте ще раз.",
    ),
    (
        "That token belongs to an integration, and integrations can't sign in here; use your own token.",
        "Це токен інтеграції, а інтеграції тут не входять. Візьміть свій власний.",
    ),
    (
        "This sign-in form expired; paste your token again.",
        "Ця форма входу застаріла. Вставте токен ще раз.",
    ),
    (
        "Too many attempts with an unknown token from this address; try again in {minutes} min.",
        "Забагато спроб із невідомим токеном із цієї адреси. Спробуйте знову через {minutes} хв.",
    ),
    ("Paste your token", "Вставте свій токен"),
    (
        "You got it when you joined, or from an admin of your project. If it is lost, an admin makes a new one for you on the page of the project.",
        "Ви отримали його, коли приєдналися, або від адміністратора проєкту. Якщо його втрачено, адміністратор зробить новий на сторінці проєкту.",
    ),
    ("Session ended", "Сеанс завершено"),
    (
        "Your session ended — sign in again",
        "Ваш сеанс завершено: увійдіть знову",
    ),
    (
        "Signing in with this link needs scripts, which this browser does not run here. Allow them for this address, or {way}.",
        "Щоб увійти за цим посиланням, потрібні скрипти, а браузер їх тут не виконує. Дозвольте їх для цієї адреси або {way}.",
    ),
    ("sign in with your token", "увійдіть зі своїм токеном"),
    ("Join a project", "Приєднання до проєкту"),
    (
        "Joining a project needs scripts, which this browser does not run here. Allow them for this address, or open the link in another browser.",
        "Щоб приєднатися до проєкту, потрібні скрипти, а браузер їх тут не виконує. Дозвольте їх для цієї адреси або відкрийте посилання в іншому браузері.",
    ),
];
