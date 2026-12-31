# Approve a release

**Candidates** shows what your team wants to publish. A candidate is a set of changes that a machine joined and checked
together. It is published only after a person approved it.

## Decide on a candidate

When a candidate waits for you, **Now** has the card **Approve**. When somebody else proposed it, a message stands in
**Inbox** under **From yw** too.

1. Open **Candidates**. The number beside it says how many wait for you.
2. Press the title of one under **Waiting for your approval**.
3. Read what it brings and where it goes:
   - **Changes** names each change with its commit. Look at them where you review code: these commits go out.
   - **How it is published** names the program, and its settings say where that publishes.
   - **The way back** says what worked there before, and what somebody has to do by hand to return to it.
   - **Not all that candidate … brought is in it** names what the version before has and this one lacks. Whoever uses it
     loses that. When the page says that this is not known, that nobody compared the two, or that a later version went
     out since, ask whoever proposed it.
4. Press **Go to your decision** at the top.
5. Press **Approve**. To say no, open **Decline it**, write why, and press **Decline**.

Your approval holds for these commits and this way to publish only. When you decline, the candidate closes, and whoever
proposed it reads your words.

When a candidate **waits for approval** and you see no **Approve**, the decision is not yours. **Who may approve it**
names whom to ask. Whoever proposed a candidate may be left out there: a project can ask for a second person.

## Have it published

Approving publishes nothing. Somebody who publishes for the project gives the command that stands under **To publish
it**, in a terminal on the machine that is named there. The mark beside the candidate then says how far it is:

- **approved**: nobody began to publish it.
- **being published**: the program is at work.
- **accepted, not live yet**: the request was taken, and the version does not work there yet.
- **published**: the version works.
- **failed**: the page says why. The candidate is closed.
- **needs another approval**: whoever approved it may not do that any more. To let it go out, somebody who is named
  under **Who may approve it** presses **Approve**. To stop it, [take it back](candidates.md#take-a-candidate-back), or
  [give its publication up](candidates.md#give-a-publication-up) when that began.
- **needs to be proposed anew**: after this candidate was proposed, another one was published to the same place, or
  failed there. Nobody can approve or publish this one any more. Whoever proposed it takes it back and proposes it
  again.

## Take a candidate back

You can do this when you proposed the candidate or may approve it, and nobody publishes it yet.

1. Open the candidate and press **Go to your decision**.
2. Open **Take it back**. Say why, if you want to.
3. Press **Withdraw**.

The candidate closes and is not published. It can be proposed again.

## Give a publication up

Do this when the page says that nothing was heard of the program, and nobody can find out how it ended. Until then no
other candidate can go to the same place.

1. Have the command under **To publish it** given once more. It asks the program what became of its work, and often that
   settles it. While the candidate **needs another approval**, the command is not there: somebody who is named under
   **Who may approve it** presses **Approve** first. When nobody can, go on with the next step.
2. If that does not settle it, look yourself at what works there.
3. Open **Give the publication up**, and write what is known.
4. Press **Give it up**.

The candidate closes as failed. When it is proposed and published again, the program may do its work a second time. Only
somebody who may approve the candidate has this form.

When the publication went on after you opened the page, yw says so and closes nothing. Read the page again, and decide
then.
