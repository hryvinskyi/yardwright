# Set up your machines and yw

A machine is a computer of yours with the code of the project and the `yw` program. Your runs work there. It takes them
from the browser while it listens.

## Have a machine listen

You need this on that computer once. The [description of
runs](https://github.com/hryvinskyi/yardwright#what-a-run-needs) says how to set each of them up.

- The `yw` program, signed in as you with `yw login`.
- A program for the agents, prepared for runs.
- GitHub's program `gh`, signed in as you.
- The file `.git/yw/run.toml` in the folder with the code, which names at least one check.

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

**Commands…**, **Worktrees…** and **Agent tools…** change what runs on your computer, so the page asks for a code
that only the computer shows.

1. On that computer, press Ctrl-C to end the listening, and run `yw run listen --commands-from-browser`.
2. In **Settings**, press the button at that machine.
3. Type the code from the terminal, and press **Open**.
4. Make the change, and press **Save**.

## Suit the pages to yourself

All of it is in **Settings**, and acts at once:

- **Appearance**: light or dark colours, or those of your system.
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
