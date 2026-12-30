# Start and stop a run

A run is the work of your agents on one item. They change the code on a machine of yours, check it and open a pull
request. You [review that pull request](review.md) and merge it.

## Start a run

You need [a machine of yours that listens](machines.md#have-a-machine-listen).

1. Open **Kanban** and press the title of a card in **Ready**.
2. Press **Claim it…**.
3. Under **Who works on it**, choose **My agents**.
4. Read **What your agents will work by**. The agents know only what stands there, so close the form and complete the
   description when something is missing.
5. When **On which machine** offers several, choose one.
6. Press **Claim**.

![The form that claims an item, with My agents chosen and the machine alice-laptop](images/claim-light.webp)

The window of the item says on which machine the run starts. The card then goes to **Working** by itself, and later to
**Checks**, **Review** and **Needs you**.

The form offers more when your machine does:

- **Which agents**: another set of agents than the usual one.
- **Which pipeline**: other steps, such as a plan before the code.
- **Start from**: the work of another run or an open pull request, instead of the base branch.

## Follow the work

1. Open the card of the run.
2. Press **What the agent does**. Once no agent is at work, it reads **What the agent did**.

**Steps** shows each step as it happens, **Changes** the files the run changed, and **Output** what its programs
printed. Only you see them.

## Stop a run

Its machine has to listen.

1. Open the card of the run.
2. Press **Stop the run…**.
3. Press **Stop the run**.

The form says what comes of it: the agent stops, and its work stays on its branch. While the run opens its pull request,
it cannot be stopped.

## Have a run go on

A run waits after a restart of its machine, or when something there held it up.

1. Open the card of the run and read why it stands still.
2. Settle the cause on that machine, and [have it listen](machines.md#have-a-machine-listen).
3. Press **Have it go on…**, then **Have it go on**.

The run goes on from where it stopped.
