// @ts-check
/** The texts of the start of a run: its machine, its agents, and where it begins, in Ukrainian. */

export const TEXTS = Object.freeze({
  // kanban-claim-agents
  'On which machine': 'На якій машині',
  'Which agents': 'Які агенти',
  'Which pipeline': 'Який пайплайн',
  'As the machine decides': 'Як вирішить машина',

  // kanban-first-form
  '#{id} is completed, so no other run of it is started.': '#{id} завершено, тож інший прогін для неї не починається.',
  'You hold #{id}, so no other run of it is started.': '#{id} у вас, тож інший прогін для неї не починається.',
  '{handle} holds #{id}, so no other run of it is started.': '#{id} у {handle}, тож інший прогін для неї не починається.',
  'No other run of #{id} is started now.': 'Інший прогін для #{id} зараз не починається.',
  'It is not on the board.': 'Її немає на дошці.',
  'No run of yours by that number is over on #{id}.': 'Для #{id} немає вашого завершеного прогону з таким номером.',

  // kanban-pairs
  'Review: {agent}': 'Рев’ю: {agent}',
  'Review: nobody': 'Рев’ю: ніхто',
  'Review: nobody, so a run that has a review cannot start. {unreviewed}': 'Рев’ю: ніхто, тож прогін, що має рев’ю, не почнеться. {unreviewed}',
  'Work: {agent}': 'Робота: {agent}',
  'Choose other agents.': 'Виберіть інших агентів.',
  '{host} does not tell its agents any more.': 'Машина {host} більше не каже, які в неї агенти.',
  '{host} names no profile {profile} any more.': 'Машина {host} більше не називає профілю {profile}.',
  'Nobody reviews the work of these agents.': 'Роботу цих агентів ніхто не переглядає.',
  'No agents on {host} have a reviewer.': 'У жодних агентів на машині {host} немає рев’юера.',
  'Choose another reviewer.': 'Виберіть іншого рев’юера.',

  // kanban-pipelines
  'By the item’s label, then by the run settings there, then the usual steps.': 'За міткою задачі, потім за тамтешніми налаштуваннями прогону, потім звичайні кроки.',
  '{host} names no pipeline {chosen} any more.': 'Машина {host} більше не називає пайплайна {chosen}.',
  'Choose another pipeline.': 'Виберіть інший пайплайн.',

  // kanban-start-choice
  'Reading what the item says…': 'Читаю, що в задачі…',
  'The item is not in this project any more.': 'Цієї задачі в проєкті вже немає.',
  'What the item says could not be read. Close this form and open it again.': 'Не вдалося прочитати, що в задачі. Закрийте цю форму й відкрийте її знову.',
  'Choose a machine.': 'Виберіть машину.',
  '{host} does not listen any more. Choose another machine.': 'Машина {host} більше не слухає. Виберіть іншу.',
  'Choose another machine.': 'Виберіть іншу машину.',

  // kanban-start-from
  'Which run': 'Який прогін',
  'Looking at the runs on {host}…': 'Дивлюся на прогони на машині {host}…',
  '{host} has no run that another can begin from.': 'На машині {host} немає прогону, з якого може початися інший.',
  'Not every run is here.': 'Тут не всі прогони.',
  'Pull request {pull}': 'Pull request {pull}',
  'Start from': 'З чого почати',

  // kanban-start-like
  'That run did not say which agents it had and where it began. Look at both here.': 'Той прогін не сказав, які агенти в нього були й звідки він почався. Перевірте тут і те, і те.',
  'The place the earlier start was to begin from is not known here. Choose it again.': 'Звідки мав початися попередній, тут невідомо. Виберіть знову.',
  'That run did not say on which machine it worked.': 'Той прогін не сказав, на якій машині працював.',
  'The earlier one was for a checkout on {host} that does not listen now.': 'Попередній був для робочої копії на машині {host}, яка зараз не слухає.',
  'The earlier one was for {host}.': 'Попередній був для машини {host}.',
  '{host} listens in more than one checkout. Choose the one to work in.': 'Машина {host} слухає в кількох робочих копіях. Виберіть, у якій працювати.',
  'On {host} no run can work with the agents of profile {profile} now.': 'На машині {host} зараз жоден прогін не може працювати з агентами профілю {profile}.',
  'On {host} no run can follow the pipeline {pipeline} now.': 'На машині {host} зараз жоден прогін не може йти пайплайном {pipeline}.',
  'The earlier one was to begin from {pull}, and none can now: {why}': 'Попередній мав початися з {pull}, а зараз із нього не можна: {why}',
  'The earlier one was to begin from the work of {run}, which {host} does not offer now.': 'Попередній мав початися з роботи {run}, а машина {host} зараз її не пропонує.',
  'The earlier one was to begin from the work of {run}, which is not among the runs {host} named. Only its latest are named.': 'Попередній мав початися з роботи {run}, а її немає серед прогонів, які назвала машина {host}. Названо лише останні.',
  'The earlier one was not to begin from the base branch.': 'Попередній мав початися не з базової гілки.',

  // kanban-start-more
  'More about its pull request': 'Більше про його pull request',
  'Base branch': 'Базова гілка',
  'They work from it, and a pull request of theirs goes to it. Leave it empty for the one the run settings on that machine name.': 'Від неї працюватимуть агенти, і в неї піде їхній pull request. Залиште порожнім, щоб узяти ту, яку називають налаштування прогону на тій машині.',
  'Branch name': 'Назва гілки',
  'The branch the run makes for its work. Leave it empty and the machine names it.': 'Гілка, яку прогін створить для своєї роботи. Залиште порожнім, і назву дасть машина.',
  'It opens': 'Його pull request',
  Draft: 'Чернетка',
  'Ready for review': 'Готовий до рев’ю',

  // kanban-start-point
  'The base branch': 'Базова гілка',
  'An open pull request': 'Відкритий pull request',
  'The work of another run': 'Робота іншого прогону',
  'Write the number of a pull request, such as 12, or its address on GitHub.': 'Напишіть номер pull request, наприклад 12, або його адресу на GitHub.',
  'Choose a pull request.': 'Виберіть pull request.',
  'The pull request is not read yet.': 'Pull request ще не прочитано.',
  'No run can begin from {pull}: {why}': 'З {pull} прогін початися не може: {why}',
  'Agree first that the code of {pull} runs on {host}.': 'Спершу погодьтеся, що код {pull} виконуватиметься на машині {host}.',
  'The runs are not read yet.': 'Прогонів ще не прочитано.',
  'Choose a run.': 'Виберіть прогін.',
  'It begins from the last commit of that branch, which stays as it is. Its pull request goes where the one of that run was to go.': 'Він почнеться з останнього коміту тієї гілки, а вона залишиться, як є. Його pull request піде туди, куди мав піти pull request того прогону.',
  'It begins from what that pull request shows: what that run did not publish is not in it. Its own pull request goes into the branch of that one.': 'Він почнеться з того, що показує той pull request: чого той прогін не опублікував, того не буде. Його власний pull request піде в гілку того.',
  'Where the project protects branches, a merge there completes the item only when that branch is one of them. Once that branch is deleted, GitHub may have the pull request go elsewhere.': 'Якщо проєкт захищає гілки, злиття там завершить задачу, лише коли та гілка — одна з них. Коли ту гілку видалять, GitHub може перевести pull request на іншу.',

  // kanban-start-pull
  'by {author}': 'автор: {author}',
  'into {branch}': 'у {branch}',
  'from {branch}': 'з {branch}',
  'From a fork': 'З форку',
  'Or type its number': 'Або введіть його номер',
  'Or paste its address on GitHub. {host} looks for it.': 'Або вставте його адресу на GitHub. Його знайде машина {host}.',
  'Looking for it on {host}…': 'Шукаю його через машину {host}…',
  'Which pull request': 'Який pull request',
  'Search the pull requests': 'Шукати серед pull requests',
  Search: 'Шукати',
  'Looking at the pull requests on {host}…': 'Дивлюся на pull requests через машину {host}…',
  'The code of {pull} comes from a fork': 'Код {pull} — з форку',
  'The checks, the preparation of the tree and the agent run this code on {host} with your rights.': 'Перевірки, підготовка дерева й агент виконують цей код на машині {host} з вашими правами.',
  'It can do everything you can do there: read, change and delete your files, your home directory included, use the programs you are signed in to, and send what it finds elsewhere.': 'Він може там усе, що можете ви: читати, змінювати й видаляти ваші файли разом із домашньою текою, користуватися програмами, у яких ви ввійшли, і надсилати знайдене назовні.',
  'The agent reads the title, the text and the changes of the pull request, and settings for agents among its files. Any of these can change what the agent does.': 'Агент читає назву, текст і зміни pull request, а також налаштування для агентів серед його файлів. Будь-що з цього може змінити те, що робить агент.',
  'The run pushes a branch with this code to the repository of the project. The CI there runs it with the secrets of the repository.': 'Прогін надсилає гілку з цим кодом у репозиторій проєкту. Тамтешній CI виконує його із секретами репозиторію.',
  'The agent gets what its program signs in with, and the values of variables that the run settings give it.': 'Агент отримує те, чим входить його програма, і значення змінних, які дають йому налаштування прогону.',
  'Your private files are not copied into the tree, so its preparation can fail without them.': 'Ваші приватні файли в дерево не копіюються, тож без них його підготовка може не вдатися.',
  'Nothing is pushed to the fork. The run opens a pull request of its own into {branch}.': 'У форк нічого не надсилається. Прогін відкриє власний pull request у {branch}.',
  'I agree that the code of {pull} runs on {host}': 'Я погоджуюся, що код {pull} виконуватиметься на машині {host}',
  'Where its work goes': 'Куди піде його робота',
  'The machine refuses both while another member’s claim names that pull request or that branch.': 'Машина відмовить в обох варіантах, доки цей pull request або цю гілку називає взята задача іншого учасника.',
  'Open a pull request of its own': 'Відкрити власний pull request',
  'It begins from the commit that {pull} shows, and its pull request goes into {branch} too. {pull} stays as it is.': 'Він почнеться з коміту, який показує {pull}, і його pull request теж піде в {branch}. Сам {pull} залишиться, як є.',
  'Push to its branch': 'Надсилати в його гілку',
  'Push to {author}’s branch': 'Надсилати в гілку, автор якої {author}',
  'Its commits go to {branch} and appear in {pull}. It opens no other pull request.': 'Його коміти підуть у {branch} і з’являться в {pull}. Іншого pull request він не відкриє.',
  'The run goes on in {pull}: it pushes to {branch} and opens no other pull request.': 'Прогін продовжує {pull}: він надсилає в {branch} і не відкриває іншого pull request.',

  // kanban-start
  'The areas of this item are in {repositories}.': 'Ділянки цієї задачі — у {repositories}.',
  'The areas you added are in {repositories}.': 'Додані вами ділянки — у {repositories}.',
  'No room now: it starts once another run there ends.': 'Зараз немає місця: почнеться, коли там закінчиться інший прогін.',
  'your claim for {label}': 'ваша взята задача {label}',
  'the claim of {handle} for {label}': 'взята задача {label} (у {handle})',
  '{handle} holds {area}': '{handle} тримає {area}',
  '{claim} already waits for {area}': 'на {area} вже чекає {claim}',
  'You hold it already. Choose your agents to go on in its pull request.': 'Вона вже у вас. Виберіть своїх агентів, щоб продовжити в її pull request.',
  '{host} is asked to start it already.': 'Машину {host} уже попросили її почати.',
  'Agents take every area the item names, and {kept}.': 'Агенти беруть кожну ділянку, яку називає задача, а {kept}.',
  '{host} listens.': 'Машина {host} слухає.',
  'None of your machines listens for {repositories}.': 'Жодна з ваших машин не слухає для {repositories}.',

  // kanban-starts
  '{host} found no pull request {sought}.': 'Машина {host} не знайшла pull request {sought}.',
  '{host} did not answer.': 'Машина {host} не відповіла.',
  'The server could not be reached, so {host} may not have been asked.': 'З сервером не було зв’язку, тож машину {host} могли й не спитати.',
  'Only the {length} that came first are here. Search for the others.': 'Тут лише ті, що прийшли першими: {length}. Решту шукайте.',
  'Not every open pull request was looked at, so more of them may fit. If yours is not here, type its number.': 'Переглянуто не всі відкриті pull requests, тож підходити можуть ще якісь. Якщо вашого тут немає, введіть його номер.',
  'None fits, but not every one was looked at. If you know its number, type it.': 'Жоден не підходить, але переглянуто не всі. Якщо знаєте номер, введіть його.',
  'No pull request is open.': 'Немає жодного відкритого pull request.',
  'No open pull request fits.': 'Жоден відкритий pull request не підходить.',
});
