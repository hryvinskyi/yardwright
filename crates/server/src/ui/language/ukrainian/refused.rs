//! What the server says of a request that no use case has heard.

pub const TEXTS: &[(&str, &str)] = &[
    (
        "too many attempts with an invalid token from this address; wait before trying again",
        "забагато спроб із недійсним токеном із цієї адреси; зачекайте, перш ніж пробувати знову",
    ),
    (
        "the service could not complete the request; try again",
        "сервіс не зміг виконати запит; спробуйте ще раз",
    ),
    (
        "the service took too long to answer; try again",
        "сервіс не встиг відповісти; спробуйте ще раз",
    ),
    (
        "the request body is larger than this service accepts",
        "запит більший, ніж приймає цей сервіс",
    ),
    (
        "the service is taking in as many files as it can at once; try again in a minute",
        "сервіс уже приймає стільки файлів, скільки може водночас; спробуйте за хвилину",
    ),
    (
        "the service is sending as many files as it can at once; try again in a minute",
        "сервіс уже надсилає стільки файлів, скільки може водночас; спробуйте за хвилину",
    ),
    (
        "the field '{field}' is required",
        "без поля «{field}» не можна",
    ),
    (
        "this page was opened under another session; reload it and try again",
        "цю сторінку відкрито в іншому сеансі; перезавантажте її та спробуйте ще раз",
    ),
    (
        "this token signs nobody in; it is not known here, or it works no more",
        "із цим токеном не ввійти: тут його не знають або він уже не діє",
    ),
    (
        "this page was opened too long ago, or another link was opened in this browser since; open the link again, or ask for another one",
        "цю сторінку відкрито надто давно або в цьому браузері вже відкрили інше посилання; відкрийте посилання ще раз або попросіть інше",
    ),
    (
        "this page was opened too long ago, or the link was opened again in this browser since; open the link of the invitation again",
        "цю сторінку відкрито надто давно або посилання в цьому браузері вже відкрили знову; відкрийте посилання із запрошення ще раз",
    ),
];
