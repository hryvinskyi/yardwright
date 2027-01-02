# When something does not work

Find what the page says. When nothing here helps, ask an admin of your project: **Project** names them. To open it,
press the name of the project at the top of the left panel.

## None of your machines listens

A run needs a machine that listens. See [Have a machine listen](machines.md#have-a-machine-listen). When the machine
sleeps, wake it. When it was restarted, run the command there again.

## gh is not installed, or gh is not signed in

The machine could not open a pull request. So it is offered only for work that ends with an answer, when it has a
pipeline for that. On that computer, install the GitHub CLI if it is missing, and run `gh auth login`. The page offers
the machine for all work within seconds.

## The yw on a machine is too old for this

1. On that computer, run `yw self-update`.
2. End the listening with Ctrl-C.
3. Run `yw run listen` again, with `--commands-from-browser` if it had that before.

## A button of a machine is missing

- **Commands…**, **Pipelines…**, **Worktrees…**, **Agent tools…**, **Look at the project…** and **Check this machine…**
  are there while the machine listens with a code. See [Change what runs execute](machines.md#change-what-runs-execute).
- When it does, or when **Stop listening…** is missing, [its yw is too
  old](trouble.md#the-yw-on-a-machine-is-too-old-for-this). **Settings** shows the version at each machine.

## This checkout has no run settings yet

Nothing says there how the work of a run is judged. [Have yw find the checks of the
project](machines.md#have-yw-find-the-checks-of-a-project).

## A run does not start

The card says what your request waits for:

- **does not listen**: start the listening on that machine.
- **has no room**: the machine is at its limit. The run starts when another one there ends.
- **cannot do it yet**: the card says what the machine lacks.
- **did not take it**, or **Did not start**: open the card and read the reason. **Try again…** asks once more.
- **said nothing**: the run may have begun. Look at that machine before you ask again.

**Take it back** withdraws a request that still waits.

## Nothing works on it now, or Held up by the machine

The run stands still: its machine was restarted, or something there stopped it. See [Have a run go
on](runs.md#have-a-run-go-on).

## Run failed

Open the card to read why, and press **What the agent did** to see the last steps. The work stays on its branch. Say
more in the description of the item, or settle the cause on the machine, and start a new run.

## An answer was saved, and the run still waits

The machine of the run has not taken the answer. See that it is on. **Still waiting?** under your answer names the command
to run there. Your answer stays.

## You cannot take an item

- **Another member holds it**, or a part of the code it needs. Open the card and press **Write to** and their name.
- **Its work went silent**: nothing was heard of it for long. Press **See the claim**, where you can take it over.
- **It waits** for another item or for a decision. The card says for which.

## Somebody changed the item after this form was opened

Read what the item says now in the form, and press its button again.

## Not connected

The page shows how things were when the connection was lost, and connects again by itself. What you typed stays. Send it
when the message is gone.

## Your session ended

Press **Sign in**, and paste your token, or have [a link sent to you by
mail](machines.md#sign-in-with-a-link-sent-by-mail). If you lost the token, an admin makes a new one for you.

## The mail with the link does not come

The page says the same for every address, so it does not tell you what is wrong.

1. Look among the spam.
2. Wait a minute, and press **Send me a link** once more. After several mails, wait 15 minutes.
3. Sign in with your token. In **Settings**, under **Signing in by mail**, see that this is the address there, that it
   is confirmed, and that **Sign me in with a link sent to this address** is ticked. When something is missing there,
   [set it up](machines.md#sign-in-with-a-link-sent-by-mail).
4. When it says there that mail did not reach your address, nothing more is sent to it. Write the address again, press
   **Send me a code**, confirm it, and tick the box again.

If all of that is so, tell whoever runs your server.

## Too many links were asked for from your network

Wait as long as the page says, and press **Send me a link** again. Or sign in with your token.

## This link signs nobody in any more

A link works once.

- **From a mail.** It works for 15 minutes, and signing in with another one ends it. Ask for a new one where you sign
  in.
- **From your terminal.** It works for one minute, and a newer one ends it. Run `yw open` again.

If you did not use the link yourself, somebody else may have: whoever reads your mail, or whoever saw your terminal.
Have an admin of your project make a new token for you. That signs you out of every browser and removes the address.

## A machine did not answer about its candidates

The machine sleeps, or has lost its connection. Wake it, see that it listens, and press **Ask again**.

## It is not known whether a machine began what you asked for

The answer was lost on its way. Press the button that stands there once more: **Try again** in a row, **Check them** in
the form, or **Publish it**. The machine begins the same thing only once.

When no checkout listens there, [have it listen](machines.md#have-a-machine-listen) first.

## It is not known what came of it

The machine began what you asked for, and its end was not heard. See that the machine listens. For a publication, press
**Go on** or **Publish it**. For anything else, read how the candidate stands, and press the button again when it is not
done.

## Something is at work on the candidates there

A command in the terminal of that machine, or something you asked for before, is at work. Wait for its end.

## The button Check changes together is not there

The page says why: the checkout needs the file `.git/yw/release.toml`, the file names no scenario, or it cannot be used.
Put the file right on that computer. See [Check changes together](candidates.md#check-changes-together).

## The machine lacks a variable

A command in `.git/yw/release.toml`, or the program that publishes, takes a variable, such as the address of a database,
that was not set where you started the listening.

1. On that computer, end the listening with Ctrl-C.
2. Set the variable in the terminal, and start the listening there again. When a service has the machine listen, set it
   in the service, and start that again.

## Publish it is not there

It is on the page of an approved candidate for those who may publish it. Find what the page says:

- It names none of your machines: none that listens has checked this candidate. [Have the machine
  listen](machines.md#have-a-machine-listen) that is named above the command.
- **lets it be published from a terminal only**: give the command there. To have the button too, whoever set that
  machine up adds `from_browser = true` under `[candidates.publication]` in `.git/yw/release.toml`.
- **The publication takes** a variable: see [The machine lacks a variable](trouble.md#the-machine-lacks-a-variable).
- **names no way to publish it**, **does not name the scenario**, **has no file any more** or **cannot be used**:
  `.git/yw/release.toml` on that computer was changed after the check. Put it back.

When there is no **To publish it** at all, the mark of the candidate says why: it waits for an approval, needs another
one or has to be proposed anew, it is being published at this moment, or it is closed.

## A machine did not publish a candidate

The page says that the machine **did not publish it**, and gives the machine's reason below. Often something moved after
the approval: a branch, the base, or what was published there before. Then whoever proposed the candidate [takes it
back](candidates.md#take-a-candidate-back), has the changes checked again and proposes the result. Otherwise put right
what the words name, and press **Publish it** again.

## This browser cannot seal what it sends

The commands of a machine open only on a page whose address begins with `https://`. Ask who runs your server for that
address, or change the commands on the machine itself.

## The pages look or work oddly in one browser

The browser keeps your choices and what you typed and did not send. Have it start again:

1. Copy what you typed and still need.
2. Open **Settings**, and under **What this browser keeps** press **Forget it…**.
3. Read what goes, and press **Forget it**.

You stay signed in. What is on the server stays there.

## yw itself does something wrong

1. Open **Settings**, and press **Report a problem with Yardwright…**.
2. Read the text. It names the release and your browser, and nothing of your project.
3. Press **Go on to…**, and say what happened on the page that opens.
