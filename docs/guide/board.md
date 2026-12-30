# Use the board

**Kanban** shows the work of the project. Each card is one item: a thing to do. Its column says how far the work got.

![The board: six columns of cards, and under them the lines Waiting and History](images/board-light.webp)

- **Ready**: anybody can take it.
- **Working**: a person or an agent works on it.
- **Checks**: the checks of a run are at work.
- **Review**: its pull request is in review.
- **Needs you**: the work waits for a person.
- **QA**: the finished work is being tested.
- **Waiting**, under the columns: it cannot start yet, and the card says why.
- **History**, under the columns: it was completed lately.

## Create an item

1. Press **New item**.
2. Write a **Title**.
3. Under **What has to be true when it is done**, say what you want. Your agents work by these words.
4. Add files when they help: agents read them too.
5. Press **Create**.
6. When **Already open** names similar items, choose how yours relates to each, and press **Create** again.

The new card stands in **Ready**.

## Find a card

Type a number, a word of the title or a label into **Number, title, label…** above the cards. **Mine** shows your cards,
and **Needs me** those that wait for you. **List** shows the same cards as rows.

## Take an item yourself

Take an item before you change its code, so that nobody else changes the same places.

1. Press the title of the card.
2. Press **Claim it…**.
3. Under **Who works on it**, choose **I do**.
4. Under **Areas nobody else may edit meanwhile**, keep the ticks at the parts of the code you will change. Add other
   parts with **Add an area…**.
5. Press **Claim**.

The card stands in **Working** under your name. To give the item to your agents instead, see [Start and stop a
run](runs.md).

## Move a card

1. Drag the card to a column. You can also open the card, press **Move…** and choose the column.
2. Read the form that opens: it says what will happen.
3. Press its button.

A card goes only where a person can put it. When a column refuses it, yw says why and offers what you can do. A run
moves its card by itself. yw never merges a pull request for you.

## Hold an item back

An item can be held while nobody has it. Release yours first.

1. Open the card.
2. Press the button with the three dots, and then **Hold it…**.
3. Choose what it waits for, and press **Hold**.

The card goes to **Waiting**. To free it, open it and press **Lift the hold…**.

## Give an item back or drop it

Open the card and press **Release it…** when you stop working on an item. Others can then take it.

When nobody is to do the item, release it if you hold it, and press **Drop it…**. The button may stand behind the three
dots. What was written about the item stays.

## Change several cards at once

1. Tick the box on each card.
2. In the bar under the board, choose what to do with them.
3. Fill in the form once for all of them, and send it.
