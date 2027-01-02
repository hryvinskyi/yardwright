# Check, approve and publish a release

Changes that pass their checks one by one can still break each other. A **candidate** is a set of changes that a machine
joined and checked together. **Candidates** shows yours under **On your machines**, where only you see them, and below
them what your team wants to publish. A candidate is published only after a person approved it.

If you were asked to approve one, begin with [Decide on a candidate](candidates.md#decide-on-a-candidate).

## Check changes together

You need two things on a computer of yours:

- It [listens](machines.md#have-a-machine-listen).
- The file `.git/yw/release.toml` in the folder with the code says what the changes are joined to and how they are
  checked. Each way to do that is a scenario. [Check changes that go out
  together](https://github.com/hryvinskyi/yardwright/blob/main/docs/releases.md#check-your-first-candidate) shows how to
  write the file.

Then have the changes checked:

1. Open **Candidates**, and press **Check changes together…**.
2. When the form asks, choose the machine under **Where**, and the scenario under **By which scenario**.
3. Choose the changes: tick pull requests, or open **Branches** and tick branches. They are joined in the order in which
   you tick them. When the form offers **Those that the project lists**, that takes the list that the project makes
   itself; for a choice of your own, take **These ones**.
4. Read what the form says of variables that the machine does not have. Without them a check can fail, and the changes
   are blamed for that. See [The machine lacks a variable](trouble.md#the-machine-lacks-a-variable).
5. Press **Check them**.

The candidate appears under **On your machines** and shows how many trials were made. You can close the page: the check
goes on. To end it early, press the name of the candidate, and then **Stop the check**. Until the changes are put
together there is no name to press, and the button stands under the row. What was tried is kept.

The commands of a check run the code of the changes on your computer, with your rights. Pick only changes whose authors
you trust.

## Act on what the check found

Press the name of the candidate under **On your machines** to read what was found and what the checks printed.

- **Passed**: the changes work together. [Propose it](candidates.md#propose-a-candidate).
- **Its changes break it**, **1 change breaks it** or **2 changes break it**: read which changes fail. Correct one of
  them, or press **Check without …** to check the rest.
- **The base fails**: the check fails without any of the changes too. Put that right, and press **Check again**.
- **Not steady**: the same check failed and passed on the same commits. Mend the check, and press **Check again**.
- **No answer**: something that the check needs was not there. Put that right on the machine, and press **Go on**.
- **Stopped** or **Not checked to the end**: press **Go on**. What was tried is not tried again while the base and
  the changes are the same. When one of them moved, that is another candidate, and it is checked from the beginning.

**Tell the items** writes a note on the work item of each change that breaks the candidate. Everybody in the project
reads it, and it holds the commands of the checks. The button is there when the list of the project names the items.

**Remove…** deletes what the machine keeps of the candidate. No branch changes.

## Propose a candidate

Open a candidate that passed, and press **Propose it**. Those who may approve it get a message, and it moves into the
list of the team. Nothing is published.

When the button is missing, the file `.git/yw/release.toml` names no way to publish this candidate. When the page says
**It was not proposed:** and names a variable, the program that publishes needs it. See [The machine lacks a
variable](trouble.md#the-machine-lacks-a-variable).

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

Approving publishes nothing. Somebody who publishes for the project does that, from a machine of theirs that checked the
candidate and listens. The file `.git/yw/release.toml` there has to let it be published from the browser:

1. Open the approved candidate, and go to **To publish it**.
2. Press **Publish it**.
3. Read where it goes and which changes it brings. When several of your machines have it, choose one.
4. Press **Publish it** again. You cannot stop it from the page after that.

When the button is missing, a line in its place may say why: see [Publish it is not
there](trouble.md#publish-it-is-not-there). The command under **To publish it** does the same in a terminal on the
machine that is named there.

When the publication was broken off, the button says **Go on**. Press it: the program that publishes is first asked what
came of the attempt before.

The mark beside the candidate says how far it is:

- **approved**: nobody began to publish it.
- **being published**: the program is at work, or the publication was broken off. Then the button says **Go on**.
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

1. Have whoever published it press **Go on** under **To publish it**, or give the command there once more. That asks the
   program what became of its work, and often it settles the matter. While the candidate **needs another approval**,
   neither is there: somebody who is named under **Who may approve it** presses **Approve** first. When nobody can, go
   on with the next step.
2. If that does not settle it, look yourself at what works there.
3. Open **Give the publication up**, and write what is known.
4. Press **Give it up**.

The candidate closes as failed. When it is proposed and published again, the program may do its work a second time. Only
somebody who may approve the candidate has this form.

When the publication went on after you opened the page, yw says so and closes nothing. Read the page again, and decide
then.
