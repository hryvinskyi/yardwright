# Answer and direct an agent

An agent asks when it cannot decide something by itself. Its run then waits for you. You can also write to an agent that
asked nothing.

## Answer a question

1. Open **Questions**. The number beside it says how many wait.
2. Read the question. The number above it leads to the item it is about.
3. Answer each part of it. Where the agent offers answers, choose one, or choose **In my own words, below** and write
   yours.
4. Press **Send answer**.

![A question with two answers to choose from and a field for your own words](images/question-light.webp)

The page says **Answer saved**, and the run goes on once its machine has the answer. The answer is kept in the notes of
the item, which the team can read. Leave passwords and tokens out.

## Be told when an agent asks

**In the browser.** On **Questions**, press **Enable browser alerts**. **Alerts** on **Kanban** is the same switch, and
**Sound** beside it adds a sound. The alerts work in that tab, while it is open:

- Every page calls you when an agent asks something.
- **Kanban** also calls you when a run of yours stops, is ready for you or has its answer.

**When no page is open.** Have the questions sent to Telegram or by email:

1. For email, take steps 1 and 2 of [Sign in with a link sent by mail](machines.md#sign-in-with-a-link-sent-by-mail).
   When **Settings** has no **Signing in by mail**, run `yw notify email` and your address in a terminal instead. For
   Telegram, run `yw notify telegram` there.
2. On **Questions**, under **Question alerts**, tick **Telegram** or **Email**, and press **Save**.

When the page says that these alerts are unavailable on this server, only those of the browser work.

## Tell an agent something

1. Open the card of the run.
2. Press **What the agent does**, or **What the agent did**.
3. Write under the steps, in **Tell the agent something**. **Add a picture** shows the agent what you mean.
4. Press **Tell it**.

A working agent hears you between two pieces of its work. Until then you can press **Change it** or **Take it back**.

When the pull request of the run waits for you, the agent hears you once you press **Have it go on…**. Its machine has
to listen for that. The agent then works on in the same pull request.

## Go back to an earlier answer of the agent

Do this when the agent took a wrong turn.

1. Under the last answer that was still right, press **Go on from here…**.
2. Under **What to do instead**, say what you want.
3. Tick **Bring the files back too** to undo in the files what came after it.
4. Press **Go back**.

The steps after that answer stay to be read, marked as set aside.
