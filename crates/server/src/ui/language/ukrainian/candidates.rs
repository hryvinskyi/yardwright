//! The page Candidates.

pub const TEXTS: &[(&str, &str)] = &[
    (
        "sets of changes checked together, before they are published",
        "набори змін, перевірені разом, до їх публікації",
    ),
    ("waits for approval", "чекає на схвалення"),
    ("approved", "схвалено"),
    ("needs another approval", "потрібне інше схвалення"),
    ("needs to be proposed anew", "треба подати знову"),
    ("being published", "публікується"),
    ("accepted, not live yet", "прийнято, ще не працює"),
    ("published", "опубліковано"),
    ("failed [a candidate]", "не вдалося"),
    ("declined", "відхилено"),
    ("taken back", "відкликано"),
    ("Waiting for your approval", "Чекають на ваше схвалення"),
    ("Open [candidates]", "Відкриті"),
    ("Closed [candidates]", "Закриті"),
    ("{name} for {recipient}", "{name} для {recipient}"),
    ("Show more that closed", "Показати більше закритих"),
    (
        "Older open ones are not shown.",
        "Давніших відкритих тут не видно.",
    ),
    (
        "These are the last {count} that closed. Older ones are not shown.",
        "Це останні закриті, {count}. Давніших тут не видно.",
    ),
    (
        "No candidate was proposed yet.",
        "Жодного кандидата ще не подано.",
    ),
    (
        "A candidate is a set of changes that a machine joined and checked together. Whoever checked it proposes it above, while their machine listens, or with {command}, and then it waits here for approval.",
        "Кандидат — це набір змін, які машина склала й перевірила разом. Хто його перевірив, той подає його вище, поки його машина слухає, або командою {command}, і тоді він чекає на схвалення тут.",
    ),
    ("Candidate", "Кандидат"),
    ("Candidate {id}", "Кандидат {id}"),
    (
        "Pick a candidate to see what goes out with it, how it was checked and how the version before it is brought back.",
        "Виберіть кандидата, щоб побачити, що з ним вийде, як його перевірено і як повернути попередню версію.",
    ),
    ("There is no such candidate.", "Такого кандидата немає."),
    (
        "The address may be wrong, or the candidate closed so long ago that yw does not keep it any more.",
        "Можливо, адреса хибна, або кандидата закрито так давно, що yw його вже не зберігає.",
    ),
    ("It was declined.", "Його відхилено."),
    (
        "It was taken back before anything was published.",
        "Його відкликано до публікації.",
    ),
    ("Published as {version}.", "Опубліковано як {version}."),
    (
        "The program does not say of which commit that version is.",
        "Програма не каже, з якого коміту ця версія.",
    ),
    ("Its publication failed.", "Публікація не вдалася."),
    (
        "{version} works there, and that is another commit, {commit}.",
        "Там працює {version}, а це інший коміт, {commit}.",
    ),
    (
        "It was given up, and whether it was published is not known.",
        "Публікацію кинуто, і чи вийшла версія, невідомо.",
    ),
    (
        "After this was proposed, {version} was published there, {time}.",
        "Після подання цього кандидата там опубліковано {version}, {time}.",
    ),
    (
        "After this was proposed, the publication of another candidate failed there, {time}.",
        "Після подання цього кандидата там не вдалася публікація іншого, {time}.",
    ),
    (
        "So this one cannot be published any more. Whoever proposed it takes it back and proposes it anew: then it is compared with the last version published there.",
        "Тому цього вже не опублікувати. Хто його подав, має відкликати його й подати знову: тоді його порівняють з останньою версією, яку там опублікували.",
    ),
    (
        "The program refused to publish it.",
        "Програма відмовилася публікувати.",
    ),
    ("Nothing was published.", "Нічого не опубліковано."),
    (
        "The request to publish it was accepted as {name}. The version does not work there yet.",
        "Прохання опублікувати прийнято як {name}. Версія там ще не працює.",
    ),
    (
        "The program began to publish it and did not finish.",
        "Програма почала публікувати й не закінчила.",
    ),
    (
        "The program was let publish it, and may work until {time}.",
        "Програмі дозволено публікувати, і вона може працювати до {time}.",
    ),
    (
        "The program was let publish it, and nothing was heard of it since.",
        "Програмі дозволили публікувати, і відтоді про це нічого не чути.",
    ),
    ("Proposed by", "Хто подав"),
    ("Approved by", "Хто схвалив"),
    (
        "They may not approve it any more: somebody else has to.",
        "Ця людина вже не може схвалювати тут: має схвалити хтось інший.",
    ),
    ("Being published by", "Хто публікує"),
    ("Closed by", "Хто закрив"),
    ("Joined onto", "Складено на"),
    ("Joined commit", "Складений коміт"),
    ("Checked", "Перевірено"),
    ("Key", "Ключ"),
    ("Changes [a candidate]", "Зміни"),
    ("How it is published", "Як його публікують"),
    (
        "From the terminal of whoever publishes it takes {names}.",
        "З термінала того, хто публікує, програма бере {names}.",
    ),
    ("The way back", "Шлях назад"),
    (
        "The last version known to work there before this one is {version}: candidate {candidate} at {commit}, published {time}.",
        "Остання відома версія, яка працювала там до цієї, — {version}: кандидат {candidate} на {commit}, опубліковано {time}.",
    ),
    (
        "yw knows of no version that worked there before.",
        "Про версію, яка працювала там раніше, yw не знає.",
    ),
    (
        "Something else may be there: after that came candidate {candidate}, and its publication failed {time}.",
        "Там може бути щось інше: після неї був кандидат {candidate}, і його публікація не вдалася {time}.",
    ),
    (
        "An older version does not take this back. By hand:",
        "Старіша версія цього не поверне. Вручну:",
    ),
    (
        "Nobody compared it with the last version.",
        "З останньою версією його не порівняно.",
    ),
    (
        "Whether it holds all of that version is not known.",
        "Чи є в ньому все з тієї версії, невідомо.",
    ),
    (
        "It was compared with candidate {candidate}, which is not the last version there.",
        "Його порівняно з кандидатом {candidate}, а це не остання версія там.",
    ),
    (
        "It holds all that candidate {candidate} brought.",
        "У ньому є все, що приніс кандидат {candidate}.",
    ),
    (
        "Not all that candidate {candidate} brought is in it:",
        "У ньому є не все, що приніс кандидат {candidate}:",
    ),
    (
        "It is not known whether all that candidate {candidate} brought is in it:",
        "Невідомо, чи є в ньому все, що приніс кандидат {candidate}:",
    ),
    (
        "which that version was joined onto",
        "основа, на якій складено ту версію",
    ),
    ("not here, or not all of it", "тут цього немає або є не все"),
    (
        "here at another commit, {commit}",
        "тут на іншому коміті, {commit}",
    ),
    ("here at another commit", "тут на іншому коміті"),
    ("not known whether it is here", "невідомо, чи це тут є"),
    ("Who may approve it", "Хто може схвалити"),
    (
        "Nobody: the project's settings name recipients, and not this one.",
        "Ніхто: налаштування проєкту називають одержувачів, а цього серед них немає.",
    ),
    ("Nobody in the project.", "Ніхто в проєкті."),
    ("How to approve a release", "Як схвалити випуск"),
    ("Go to your decision", "До вашого рішення"),
    ("Your decision", "Ваше рішення"),
    (
        "Whoever approves this lets exactly these commits be published to {recipient} in this way.",
        "Хто це схвалює, дозволяє опублікувати саме ці коміти одержувачу {recipient} у цей спосіб.",
    ),
    ("Approve", "Схвалити"),
    ("Decline it", "Відхилити"),
    ("Why", "Чому"),
    ("Decline", "Відхилити"),
    ("Take it back", "Відкликати"),
    ("Why, if you want to say it", "Чому, якщо хочете сказати"),
    ("Withdraw", "Відкликати"),
    ("Give the publication up", "Кинути публікацію"),
    (
        "Nobody knows how this publication ended. Look at {recipient} yourself first.",
        "Чим закінчилася ця публікація, ніхто не знає. Спершу самі гляньте, що працює в {recipient}.",
    ),
    (
        "This closes the candidate as failed. Once it is proposed again it has a new key: the program does not recognise what it began, and may do it a second time.",
        "Кандидата буде закрито як невдалого. Якщо його подадуть знову, він матиме новий ключ: програма не впізнає того, що почала, і може зробити це вдруге.",
    ),
    ("What is known of it", "Що про неї відомо"),
    ("Give it up", "Кинути"),
    (
        "Something works on its publication. You can take it back at {time} at the earliest.",
        "Його публікацію зараз хтось веде. Відкликати можна не раніше {time}.",
    ),
    ("To publish it", "Щоб опублікувати"),
    (
        "In a terminal on {host}, where it was checked:",
        "У терміналі на {host}, де його перевірено:",
    ),
];
