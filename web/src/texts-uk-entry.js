// @ts-check
/** The texts of the pages that sign a person in by a link or let them join a project, in Ukrainian. */

export const TEXTS = Object.freeze({
  'No answer came.': 'Відповідь не надійшла.',

  // Signing in by a link
  'Reading the link…': 'Читаємо посилання…',
  'Sign in': 'Увійти',
  'Sign in to {project}': 'Вхід у {project}',
  'This link signs this browser in as {name}.': 'За цим посиланням браузер увійде як {name}.',
  'Go on only if you made the link yourself just now, with {command}. With the link of somebody else, you would work here as them.': 'Продовжуйте, лише якщо ви щойно самі створили посилання командою {command}. За чужим посиланням ви працювали б тут від імені іншої людини.',
  'Go on only if you asked for the link yourself, where you sign in. With the link of somebody else, you would work here as them.': 'Продовжуйте, лише якщо ви самі попросили посилання на сторінці входу. За чужим посиланням ви працювали б тут від імені іншої людини.',
  'This link signs you in to more than one project. Choose where to go on:': 'За цим посиланням можна ввійти в кілька проєктів. Виберіть, у який:',
  'Signing in…': 'Входимо…',
  'You are signed in. The page opens…': 'Ви ввійшли. Сторінка відкривається…',
  'Open the page': 'Відкрити сторінку',
  'Sign in with your token': 'Увійти зі своїм токеном',
  'Go to the page to sign in': 'На сторінку входу',
  'For another link, run {command} again.': 'Щоб отримати інше посилання, знову виконайте {command}.',
  'No answer came. Sign in again.': 'Відповідь не надійшла. Увійдіть знову.',
  'This page alone signs nobody in, as after it was loaded again.': 'Сама ця сторінка нікого не впускає, зокрема після перезавантаження.',
  'This link signs nobody in any more. It works once and for one minute, and a newer one ends it.': 'За цим посиланням уже не ввійти. Воно діє один раз і одну хвилину, а новіше посилання його скасовує.',
  'If you did not open it before, somebody else may have. Then have an admin of your project make a new token for you.': 'Якщо ви його ще не відкривали, це міг зробити хтось інший. Тоді попросіть адміністратора проєкту видати вам новий токен.',
  'This page alone signs nobody in, as after it was loaded again. Open the link in the mail once more.': 'Сама ця сторінка нікого не впускає, зокрема після перезавантаження. Відкрийте посилання з листа ще раз.',
  'This link signs nobody in any more. It works once and for 15 minutes, and signing in with another one ends it. Ask for a new one where you sign in.': 'За цим посиланням уже не ввійти. Воно діє один раз і 15 хвилин, а вхід за іншим посиланням його скасовує. Попросіть нове на сторінці входу.',
  'If you did not use it, somebody else who reads your mail may have. Then have an admin of your project make a new token for you: that signs you out of every browser.': 'Якщо ви ним не користувалися, це міг зробити хтось інший, хто читає вашу пошту. Тоді попросіть адміністратора проєкту видати вам новий токен: після цього ви вийдете в усіх браузерах.',
  'Open the link in the mail in another browser.': 'Відкрийте посилання з листа в іншому браузері.',
  'This browser kept no cookie of this page, so nobody can sign in here. Older versions of Safari keep none from an address that begins with http://.': 'Браузер не зберіг cookie цієї сторінки, тож увійти тут не можна. Старіші версії Safari не зберігають їх з адреси, що починається з http://.',
  'Open it in another browser: yw open --print shows a link at a terminal.': 'Відкрийте її в іншому браузері: yw open --print показує посилання в терміналі.',
  'This link is used up, so you may be signed in already. Open the page to see.': 'Це посилання вже використано, тож ви, можливо, вже ввійшли. Відкрийте сторінку, щоб побачити.',

  // Somebody else is signed in in this browser
  'In this browser {handle} of {project} is signed in.': 'У цьому браузері вже ввійшли як {handle} у проєкт {project}.',
  'What they typed in this tab and did not send is forgotten when they are signed out.': 'Після виходу буде забуто те, що в цій вкладці написали й не надіслали.',
  'Sign {handle} out here': 'Вийти тут із {handle}',
  'Somebody else signed in in this browser meanwhile. Say whether they may be signed out here.': 'Тим часом у цьому браузері ввійшов хтось інший. Скажіть, чи можна завершити його сеанс тут.',

  // Joining a project
  'Reading the invitation…': 'Читаємо запрошення…',
  'Join a project': 'Приєднатися до проєкту',
  'Join {project}': 'Приєднатися до {project}',
  '{name} invites you as an admin, who manages the project.': '{name} запрошує вас як адміністратора, що керує проєктом.',
  '{name} invites you as a member.': '{name} запрошує вас як учасника.',
  'The link works once, until {time}.': 'Посилання діє один раз, до {time}.',
  'How the others see you.': 'Так вас бачитимуть інші.',
  'The others write to you by it, and it cannot be changed later. Small letters, digits and -, 32 at most.': 'За ним вам пишуть інші, і змінити його потім не можна. Малі латинські літери, цифри та -, не більше 32.',
  'Small letters, digits and -, 32 at most, with a letter or a digit first.': 'Малі латинські літери, цифри та -, не більше 32, першою літера або цифра.',
  'A name has 1 to 100 characters.': 'Ім’я має від 1 до 100 знаків.',
  'This handle is taken in this project. Choose another.': 'Цей нік у проєкті вже зайнято. Виберіть інший.',
  Join: 'Приєднатися',
  'Joining…': 'Приєднуємося…',
  'No answer came. Checking whether you joined already…': 'Відповідь не надійшла. Перевіряємо, чи ви вже приєдналися…',
  'No answer came again, so you may or may not have joined. Check again: nobody joins twice.': 'Відповіді знову немає, тож невідомо, чи ви приєдналися. Перевірте ще раз: двічі ніхто не приєднається.',
  'Check again': 'Перевірити знову',
  'You joined {project}': 'Ви приєдналися до {project}',
  'You are {handle} here. This is your token. It is shown once, so keep it in a password manager:': 'Тут ви {handle}. Це ваш токен. Його показано один раз, тож збережіть його в менеджері паролів:',
  'It signs you in where you work. In a checkout of the project run {command} and paste it.': 'З ним ви входите там, де працюєте. У робочій копії проєкту виконайте {command} і вставте його.',
  'This browser is not signed in yet. Sign in with the token.': 'У цьому браузері ви ще не ввійшли. Увійдіть із цим токеном.',

  'In a browser you can also sign in with a link sent by mail, once you {set}.': 'У браузері можна входити й за посиланням із листа, коли ви {set}.',
  'confirm your mail address': 'підтвердите свою адресу пошти',

  // Why nobody joins
  'Open the link of your invitation again, as it was given to you. This page alone cannot be used, as after it was loaded again.': 'Відкрийте посилання із запрошення знову, таким, як вам його дали. Сама ця сторінка не працює, зокрема після перезавантаження.',
  'This link lets nobody join. It was used, it was withdrawn, or it is too old. Ask whoever invited you for a new one.': 'За цим посиланням не приєднатися: його вже використали, відкликали або воно застаре. Попросіть нове в того, хто вас запросив.',
  'This link lets nobody join any more. If you joined with it, ask an admin for a new token. If you did not, ask for a new link.': 'За цим посиланням уже не приєднатися. Якщо ви з ним приєдналися, попросіть в адміністратора новий токен. Якщо ні, попросіть нове посилання.',
  'This project moved to another server, so nobody joins it here. Ask whoever invited you for a link there.': 'Проєкт переїхав на інший сервер, тож тут до нього не приєднатися. Попросіть посилання туди в того, хто вас запросив.',
  'This project is to be deleted, so nobody joins it now. Ask whoever invited you.': 'Проєкт буде видалено, тож до нього вже не приєднатися. Запитайте в того, хто вас запросив.',
});
