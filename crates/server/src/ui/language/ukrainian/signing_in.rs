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
        "This sign-in form expired; fill it in again.",
        "Ця форма входу застаріла. Заповніть її ще раз.",
    ),
    (
        "Too many attempts with an unknown token from this address; try again in {minutes} min.",
        "Забагато спроб із невідомим токеном із цієї адреси. Спробуйте знову через {minutes} хв.",
    ),
    (
        "That is no mail address; check it and try again.",
        "Це не адреса пошти. Перевірте її та спробуйте ще раз.",
    ),
    (
        "Too many links were asked for from your network; try again in {minutes} min.",
        "Із вашої мережі просили забагато посилань. Спробуйте знову через {minutes} хв.",
    ),
    (
        "If a member here signs in with {address}, a link is on its way there. It works once and for 15 minutes. If none comes, ask again in a minute.",
        "Якщо хтось із учасників входить за адресою {address}, посилання вже надсилається туди. Воно працює один раз і 15 хвилин. Якщо нічого не прийде, попросіть ще раз за хвилину.",
    ),
    ("or", "або"),
    ("Your mail address", "Ваша адреса пошти"),
    (
        "A link that signs you in comes by mail, if you turned that on in your settings.",
        "Посилання для входу прийде поштою, якщо ви ввімкнули це в налаштуваннях.",
    ),
    ("Send me a link", "Надіслати посилання"),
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
