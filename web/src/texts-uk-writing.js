// @ts-check
/** The fields a person writes in, and how what they wrote is drawn, in Ukrainian. */

/** @satisfies {import('./translation.js').Texts} */
export const TEXTS = Object.freeze({
  // The marks of a text
  Formatting: 'Оформлення',
  Bold: 'Жирний',
  Italic: 'Курсив',
  'Code [a mark]': 'Код',
  'List [a mark]': 'Список',
  'Numbered list': 'Нумерований список',
  'No room for that here: {count} characters too many.': {
    one: 'Тут для цього бракує місця: {count} знак зайвий.',
    few: 'Тут для цього бракує місця: {count} знаки зайві.',
    many: 'Тут для цього бракує місця: {count} знаків зайві.',
    other: 'Тут для цього бракує місця: {count} знака зайві.',
  },
  'What to show': 'Що показувати',
  Write: 'Писати',
  Preview: 'Перегляд',
  'Nothing to show yet.': 'Показувати ще нічого.',

  // What can be put in
  'Saved texts and files': 'Заготовки та файли',
  'Too long for this field by {count} characters': {
    one: 'Довше за місце в цьому полі на {count} знак',
    few: 'Довше за місце в цьому полі на {count} знаки',
    many: 'Довше за місце в цьому полі на {count} знаків',
    other: 'Довше за місце в цьому полі на {count} знака',
  },

  // A text as it is drawn
  Done: 'Зроблено',
  'Not done': 'Не зроблено',
  Code: 'Код',
  Table: 'Таблиця',
});
