# Set up your machines and yw

A machine is a computer of yours with the code of the project and the `yw` program. Your runs work there. It takes them
from the browser while it listens.

## Have a machine listen

You need this on that computer once. The [description of
runs](https://github.com/hryvinskyi/yardwright#what-a-run-needs) says how to set each of them up.

- The `yw` program, signed in as you with `yw login`.
- A program for the agents, prepared for runs.
- GitHub's program `gh`, signed in as you. Only a run that ends with an answer does without it.
- The file `.git/yw/run.toml` in the folder with the code, which names at least one check. When it is not there, run
  `yw run listen --commands-from-browser` in place of steps 2 and 3, and [have yw find the checks of the
  project](machines.md#have-yw-find-the-checks-of-a-project).

Then have it listen:

1. On that computer, open a terminal in the folder with the code.
2. Run `yw run preflight`. It says what is missing, if anything.
3. Run `yw run listen`, and leave the terminal open.

The machine appears under **My machines** in **Settings**, with how many more runs it takes. Only you see it. When you
close the terminal, the runs at work go on, and the page can ask that machine for nothing until it listens again.

## Choose the agents of a machine

1. Open **Settings**, and find the machine under **My machines**.
2. Press **Change…**.
3. Choose who does the work and who reviews it, and how its pull requests look.
4. Press **Save**.

The runs that begin next work so. Those at work go on as they began.

![The form of a machine: the program, model and reasoning of who works and who reviews](images/machine-light.webp)

## Change what runs execute

**Commands…**, **Pipelines…**, **Look at the project…**, **Worktrees…** and **Agent tools…** change what runs on your
computer, so the page asks for a code that only the computer shows.

1. On that computer, press Ctrl-C to end the listening, and run `yw run listen --commands-from-browser`.
2. In **Settings**, press the button at that machine.
3. Type the code from the terminal, and press **Open**.
4. Make the change, and press **Save**.

## Have yw find the checks of a project

A check is a command that says whether the work of a run is good, such as the tests. A run needs one at least. yw finds
the checks that the project names in its own files, and makes the run settings when the machine has none.

1. Have the machine listen with a code, as in [Change what runs execute](machines.md#change-what-runs-execute).
2. In **Settings**, press **Look at the project…** at that machine.
3. If the page asks for the code, type it from the terminal, and press **Open**.
4. Under **Checks** and **Before the work**, see which commands are ticked. Tick those that runs are to execute, and
   take the tick from the others. Below each stands where the project names it, and what is not installed on that
   computer.
5. Where the page says **The project does not say which**, press the command to take.
6. If a check is missing, press **Add a check of your own**, and write its **Name** and its **Command**.
7. Read what stands under **What changes in .git/yw/run.toml**, and press **Save**.

The page says **Saved. The runs that begin next use what .git/yw/run.toml says now.** yw also remembers which commands
you left without a tick, and does not propose the same ones again. When there was nothing to decide, the form only
closes.

When the page says **Saved. No run can begin until .git/yw/run.toml names the branch.** instead, open that file on the
computer and write the line that the page shows under `[run]`. Put the names that fit your project in place of
`<remote>` and `<branch>`, for example `base = "upstream/main"`.

Do it again when the project changed. Look through the whole list then: a new command has no tick, and neither has every
one that the project words differently. What runs execute already stands under **In the settings already**, and what you
left out under **Left out before**. To change a command later or to remove one, press **Commands…**.

## Change the order of steps that runs follow

A pipeline is an order of steps, such as an answer, your approval, the work, the checks and a review. Some come with yw.
You can add your own.

1. Have the machine listen with a code, as in [Change what runs execute](machines.md#change-what-runs-execute).
2. In **Settings**, press **Pipelines…** at that machine. If the page asks for the code, type it from the terminal, and
   press **Open**.
3. To change a pipeline, press **Open** beside it. To add one, go to **New pipeline**, write its **Name**, choose what
   to **Begin with**, and press **Begin**.
4. Press **Steps**. Press a step to open it, and change its fields. **Add a step** puts one more at the end, and the
   arrows in a step move it.
5. Wait for the line under the buttons. **A run can follow this.** means that the order is right. **No run can follow
   this** says what to put right.
6. Press **Graph**. To see which steps a run would take, choose what an answer or a decision comes to. The page says
   which steps are **Taken** and which are **Left out**.
7. Read what stands under **What saving changes in the file**, and press **Save**.

The list comes back and says that the pipeline is saved. The runs that begin next can follow it. Those at work keep the
steps they began with.

**Text** shows the same pipeline as the file on that computer, and you can write there too. To go back to what a
pipeline said before, open **Versions**, press **Take** beside one, and press **Save**.

The pipeline **feature** is the usual one, and you can only look at it. Begin a new one with a copy of it to change the
steps.

## Find out what a machine lacks

Look here when runs do not start on a machine, or before the first one.

1. Have the machine listen with a code, as in [Change what runs execute](machines.md#change-what-runs-execute).
2. In **Settings**, press **Check this machine…** at that machine.
3. If the page asks for the code, type it from the terminal, and press **Open**.
4. Read **This stops its runs** first. Put each thing right on that computer, and press **Check again**.

When nothing is left there, the page says **Nothing that was found stops a run there.** What stands under **Only a run
shows this** cannot be known before a run. **Not there, and a run can do without it** needs nothing from you. When the
button is not there, see [A button of a machine is missing](trouble.md#a-button-of-a-machine-is-missing).

## Stop a machine listening

1. In **Settings**, press **Stop listening…** at that machine. The page says which runs, checks and publications of
   candidates go on, and which of your requests wait for it.
2. Press **Withdraw** at each request that you do not want carried out.
3. Press **Stop listening**.

The page says that the machine listens no more, and shows the command that has it listen again. Run that on the computer
itself, in the folder with the code. When the button is not there, see [A button of a machine is
missing](trouble.md#a-button-of-a-machine-is-missing).

## Cut off a computer that was lost or stolen

All your computers are signed in to a project with one token. A new one for you cuts off the lost computer, and signs
you out of that project everywhere else too.

1. In **Settings**, under **My machines**, press **A computer was lost or stolen…**, and read what else goes with the
   old token.
2. Get the new token. If you are an admin, run the command that the page shows, on a computer you still have, in the
   folder with the code. It shows the token once, so copy it. If you are not, ask an admin of your project for one.
3. Sign in with the new token in your browser, and with `yw login` on each computer you still have.
4. Do the same in every other project that the lost computer was signed in to. Each has a token of its own.

The code on the lost computer stays there, and so do the sign-ins of other programs. Cut those off where you made them,
GitHub first.

## Sign in with a link sent by mail

You then need no token in the browser. Not every server sends such links: when **Settings** has no **Signing in by
mail**, go on with your token.

Set it up once, within 15 minutes after you signed in. After that, **Signing in by mail** shows **Sign in again**. Press
it and sign in, and you come back to the same place.

If the page already says that your address is confirmed, take step 3 only.

1. In **Settings**, under **Signing in by mail**, write your **Mail address**, and press **Send me a code**.
2. Copy the code from the mail into **The code from the mail**, and press **Confirm the address**.
3. Tick **Sign me in with a link sent to this address**.

Take an address whose mail only you read: whoever reads it can sign in as you. From then on, to sign in:

1. On the page to sign in, write **Your mail address**, and press **Send me a link**.
2. Open the link from the mail in the browser that you want to sign in. It works once and for 15 minutes.
3. Read as whom it signs you in, and press **Sign in**. If the address is yours in several projects, choose one first.

yw also writes to the address when something waits for you. Keep your token: `yw` on your computers needs it.

## Suit the pages to yourself

All of it is in **Settings**, and acts at once, except the language:

- **Appearance**: light or dark colours, or those of your system. Under **Language**, choose **As the browser asks**,
  **English** or **Українська**. Until you choose, the pages are in the language that your browser asks for, or in
  English when it asks for neither. Your choice shows on the pages you open next. For the page you are on, press the
  button that appears under the choice, such as **Show this page in English too**. The help, what is new and the emails
  that yw sends are in English.
- **Keys**: whether **Enter** sends what you write or makes a new line.
- **Editor**: the program that opens the files of a run. For one that is not listed, choose **Another one**, write its
  **Name** and its **Address**, and press **Save**. The documentation of the editor names the address. Write `{path}`
  where the file goes, and `{line}` where the number of the line goes.
- **Alerts**: what calls you, in this tab.
- **What this browser keeps**: has all of these forgotten, with where your machines are and what you typed and did not
  send.

## Open files that are on another computer

A link to your editor opens files on the computer you sit at. When the agents work on another one that you reach over
SSH, say so once in each browser:

1. In **Settings**, under **My machines**, press **Where it is…** at that machine. It has to listen.
2. Choose **On another computer, over SSH**.
3. Under **Its name for SSH**, write the host, with your user before `@` where it needs one, like
   `alice@build.example.com`. A port goes after `:`.
4. Press **Save**.

VS Code, Cursor and Zed then open the files there. With a port, only Zed does. For the other two, give the computer a
name in `~/.ssh/config` on the computer you sit at, and write that name here.

Any other editor gets no link. Open the item, press **What the agent did**, and then **Files on** and the name of the
machine: it shows the path and the command that reaches the computer. When it shows **Open the work here** instead,
press that first.

## Save what you write often

1. In **Settings**, under **Saved texts**, press **Add a text**.
2. Give it a short **Name** and write its **Words**.
3. Press **Save**.

Type `@` and the name in any larger field to put the text in. No other member sees your texts, but whoever runs the
server can.
