# Approve and publish a release

A [candidate](releases.md) that passed its checks can go out in a way that nobody has to remember. One person proposes
it, another one approves exactly these commits, and `yw candidate publish` has your project's own program publish them.
Then it waits until the version works. yw itself deploys nothing: what reaches production is what your program does.

This page is for whoever puts a release out, and for whoever approves it. Whoever puts it out needs macOS or Linux, a
yw newer than 0.9.1, a server of the same version or a newer one, a [sign-in](../README.md#configuring-a-client), and
the checkout in which the candidate was checked. Whoever approves it needs a browser: the page **Candidates** shows what
the commands show, and [the help of the pages](guide/candidates.md) tells how to decide there. The commands work too,
with the same yw and a sign-in.

## Set it up

1. Get a program that publishes. yw brings none: [Write a program that publishes a release](release-programs.md) has one
   that pushes a tag, and says what every such program has to keep to. Put it and its manifest in a folder outside the
   checkout.

2. Name it in `.git/yw/release.toml`. This is a whole file; the parts above `[candidates.publication]` are those of
   [your first candidate](releases.md#check-your-first-candidate).

   ```toml
   [[candidates]]
   name = "release"
   base_tag = "v*"
   recipient = "production"

   [[candidates.checks]]
   name = "tests"
   command = "./test.sh"

   [candidates.publication]
   manifest = "<folder of the program>/extension.toml"
   settings = { address = "https://shop.example.com/version.json" }
   way_back = "Push the tag of the version before it again, as docs/rollback.md tells."

   [[candidates.publication.by_hand]]
   files = ["migrations/**"]
   what = "Restore the snapshot of the database that was made before the release."
   ```

   `<folder of the program>` is a full path. `settings` are those that the program asks for. `way_back` and `by_hand`
   are for the person who approves: yw shows them and does none of it.
   [`[candidates.publication]`](release-settings.md#candidatespublication) has every key.

   An approved candidate is published in a terminal. To let a checkout that listens (`yw run listen`) publish it when
   its member asks for that from the browser too, add `from_browser = true` to the table. Whoever is signed in as that
   member can then publish from anywhere, without this machine at hand. A yw that does not know this key refuses the
   whole file: update yw on each machine that has the file before you add it.

3. Say who decides. An admin adds this to the file with all of the [project's
   settings](../README.md#configuring-a-client) and gives `yw admin settings apply settings.toml`, which replaces the
   settings by the file:

   ```toml
   [[recipients]]
   name = "production"
   approvers = ["alice"]
   publishers = ["bob"]
   second_person = true
   ```

   `name` is the `recipient` of `release.toml`, in the same letters. `publishers` can be left out: any person of the
   project publishes then. With `second_person`, nobody approves what they proposed.

   Without any `[[recipients]]`, every admin approves and every person publishes. Once there is one, a candidate for a
   recipient that is not named cannot be proposed, so name them all. In both cases the name of a recipient stays as it
   was first proposed: the same name in other letters is refused.

## Publish a candidate

Whoever publishes works in the checkout, on the machine where the candidate passed.

1. Join the changes and check them, as [your first candidate](releases.md#check-your-first-candidate) shows:

   ```sh
   yw candidate check release --change origin/rates --change origin/totals
   ```

2. When it passed, propose it. `<id>` is the beginning of the candidate's id, as the check printed it and
   `yw candidate list` shows it:

   ```sh
   yw candidate propose <id>
   ```

   ```text
   Candidate e352eff1ffbf (release) for production: waits to be approved
   Proposed by bob, 2026-03-02 09:12 UTC; key e352eff1ffbf-1772442720222406
   On v1.4.1 at 8368d0dae8d0, together 188fd7d76955:
   1. origin/rates at 2efb69aac7c4 (adds 1 commit): Read the shipping rates from a file
   2. origin/totals at 48299d5dae24 (adds 1 commit): Keep the total of each order
   Passed on bob-mac, 2026-03-02 09:12 UTC: tests
   Published by example.release 1.0.0
     address = "https://shop.example.com/version.json"
   Who may approve it: alice
   The way back:
     yw knows of no version that worked there before
     Push the tag of the version before it again, as docs/rollback.md tells.
     An older version does not take this back. By hand:
       Restore the snapshot of the database that was made before the release.
       - migrations/2.sql (origin/totals)

   It is proposed. To approve it: yw candidate approve e352eff1ffbf
   ```

   Nothing is published. Those who may approve it get a message in yw.

3. Wait for the approval. The answer comes as a message too; the page **Candidates** and `yw candidate proposal <id>`
   show how far it is.

4. Publish it:

   ```sh
   yw candidate publish <id>
   ```

   ```text
   yw: The program is asked to publish it now.
   yw: The request was accepted as deploy-e352eff1ffbf-1772442720222406. Now its version has 30m to work.
   Candidate e352eff1ffbf (release) for production: published as 1.4.2 (bob, 2026-03-02 09:31 UTC)
   ```

   The way back follows, as above. Exit status 0 means that the version works at the recipient, and that the server
   wrote that down.

   A candidate can be proposed again after you looked at it. To publish only the proposal that you saw, name its
   number, which stands at the end of its key: `yw candidate publish <id> --proposal 1772442720222406`. When the
   candidate has another proposal by now, nothing is published.

   When the file says [`from_browser = true`](#set-it-up) and `yw run listen` runs in the checkout, **Publish it** on
   the page of the proposal does the same for you, and publishes only the proposal that the page shows. The
   listener needs the variables that the program asks for: start it where they are set. When something keeps it from
   publishing, the page says what.

5. For a candidate with `base_tag`, tag what went out with its version, unless your deployment does that. The commit is
   the one after `together`:

   ```sh
   git tag -a v1.4.2 188fd7d76955 -m "Release 1.4.2"
   git push origin v1.4.2
   ```

   The next candidate is joined to this tag. Without the tag it is joined to `v1.4.1` again, and takes back what this
   release brought.

**When the command was broken off, or ends with status 3, give it again.** It asks the program first what became of the
request, and goes on from there. That is safe after Ctrl+C, a crash, a lost connection and a computer that slept. After
a crash yw still counts the dead process for up to 2 minutes and refuses the command with status 1 and your own name:
wait, and give it again. On the page, **Go on** gives the same command.

## Approve a candidate

In the browser, open **Candidates**, or press the card **Approve** on **Now**. The message in your inbox names the
candidate, and leads to its page when the server knows its own address (`YW_PUBLIC_URL`).

In a terminal, `yw candidate proposals` lists all that wait. You need no checkout, unless you are signed in to several
projects: then work in a checkout of this one.

1. Look at it, and look at the changes where you review them. The commits that are named are the ones that go out.

   ```sh
   yw candidate proposal <id>
   ```

   Below `Published by` stand the settings of the program and the variables that it gets. They say where it publishes:
   the same program with another address deploys to another place.

   Read `The way back` before you decide. It names the last version that yw knows to have worked there, what your
   project says to do, and the files of this candidate that an older version does not take back. It also says when a
   later publication failed: something else may work there by now.

   Below it stands what the candidate lacks of that last version. Whoever uses it loses this when you approve:

   ```text
   Not all that candidate 5c0f1d2ea9b3 brought is in it:
     - origin/taxes at 1fbe25f51ffc (not here, or not all of it): Add the tax to each line
     - origin/rates at 07bb2d3be291 (here at another commit, 2efb69aac7c4): Read the shipping rates from a file
   ```

   A line can also name what that version was joined to. Then the candidate stands on an older state, and more is
   missing than the changes that are listed. How far you can rely on it stands under
   [What the candidate lacks of the version before](#what-the-candidate-lacks-of-the-version-before).

2. Decide:

   ```sh
   yw candidate approve <id>
   yw candidate decline <id> "The tax rates are those of last year."
   ```

   `approve` shows all of it again and asks. When somebody approved it before you, it says who and changes nothing.
   Whoever proposed the candidate reads your words when you decline.

An approval holds for this candidate, this recipient and this way to publish: the same commits, the same program, its
settings and the names of its variables. Before the publication begins, `yw candidate withdraw <id>` closes the
proposal, and so does **Take it back** on its page. Whoever proposed it, or may approve it, can do that.

An approval is a decision of a person. An agent may prepare a release, propose it and publish what was approved. It
approves only when its person said so of this very candidate. In a run and in the commands of a check, `approve` is
refused.

## What yw makes sure of

- **Only what was approved goes out.** Another commit makes another candidate, and that has no approval. Before the
  program is asked, yw reads your list of the changes, the base, the commands and the work items once more. When one of
  them moved, nothing is published, and the command names what differs. A change that is new in the list and that the
  candidate does not need is no reason.
- **Rights count at the moment they are used.** Whoever approved must still be allowed to when the program is asked, and
  so must whoever publishes.
- **What the approver read of the way back still holds.** When the publication of another candidate ended at the
  recipient after this one was proposed, whether it went out or failed, this one is proposed and approved again.
- **One publication at a time to each recipient.** Another person is told who publishes, on which machine and since
  when. A process that was silent for 2 minutes can be replaced by the same command elsewhere.
- **A request whose answer was lost is not made again blindly.** While the program of a killed command may still work,
  for up to 6 minutes, nobody asks it to publish. Then it is asked what it did.
- **An accepted request is not a version that works.** `published` is said only once the program saw the version at the
  recipient. When it is made of another commit, the publication failed.

What yw cannot make sure of:

- **That something is done once** rests on the program and on what it talks to. The program gets a key with every call,
  and has to find by it what it did before. A place that does not keep the key can be asked twice.
- **What the program loads** is not covered by the approval, nor are the values of its variables: a library that changed
  or another token go unseen.
- **Who holds the credentials can deploy without yw.** Give the token that deploys to those who publish only. Whoever
  only proposes [does not need it](release-programs.md#the-manifest-variables-and-secrets).

## What the candidate lacks of the version before

`yw candidate propose` compares the candidate with the one that was published to the same recipient last. It takes the
commits of both, asks the remote for those that the checkout does not have, and joins them to see whether that would
add anything. This takes up to 2 minutes, and a proposal is made whatever comes of it.

| What it says | What it means |
|---|---|
| `It holds all that candidate … brought` | Joining that version, or each part of it, to the candidate changes no file. |
| `not here, or not all of it` | The change would add something. It was left out on purpose, or forgotten. |
| `here at another commit, …` | A change of the same name is in the candidate, and it does not hold this commit: it was rebased, or something was taken out of it. Look at what differs. |
| `not known whether it is here` | The two change the same lines in different ways, or the commit is gone. That is so for a change that was merged as one commit and worked on since. |
| `It is not known whether all that candidate … brought is in it` | Nothing is known to be missing, and the rows below could not be told. Look at each one where you review code. |
| `It was compared with candidate …, which is not the last version there` | Another version went out after the two were compared. Have the candidate proposed again. |
| `Whether it holds all of that version is not known: the two were not compared` | The person who proposed it was told why. Have it proposed again when you need to know. |

The comparison looks at commits, not at what the program does. A change that was taken out again by a later commit, as
`git revert` does, counts as held: its own commit is there. Read such a commit where you review the changes.

A proposal keeps the comparison that it was made with. To compare anew, withdraw it and propose the candidate again.

## Set up releases that stay approved

With `base = "origin/main"`, every merge into `main` makes the candidate another one: it takes a new check, a new
proposal and a new approval. That fits a shared test build. For a release, use `base_tag = "v*"`: the candidate stays
the same until the next release [is tagged](#publish-a-candidate). After that it would take back what that release
brought, so yw does not publish it.

To publish from another machine, put the same `release.toml` and the same folder of the program there, export the
variables, and give the same `yw candidate check` first. The same base, changes, commands and recipient make the same
candidate with the same id and the same commit, so the approval holds there too.

## Give a publication up

When nobody can find out how a publication ended, because the program or the place it asked is gone, the recipient stays
taken. Look at the recipient yourself. Then somebody who may approve the candidate closes it, and says what is known:

```sh
yw candidate withdraw <id> "The deploy server was replaced; 1.4.1 works there."
```

The page of the candidate has the form **Give the publication up** for this.

yw refuses this while a process leads the publication or a program may still work, and when the publication went on
after you looked at it: then look again. A new proposal of the candidate gets
a new key, so your program does not recognise what was begun under the old one, and can do it a second time.

## Exit status

| Status | `yw candidate publish` |
|---|---|
| 0 | The version works, and the server wrote that down. |
| 1 | It ended without that. The candidate is not approved, may not go out as it is, was refused by the program, or its publication failed. Or it has another proposal than the one you named. Or another process publishes to this recipient. |
| 2 | Nothing was done: there is no such proposal, no record of the candidate on this machine, or the file or the program cannot be used. |
| 3 | It is not known yet. The version does not work yet, the server or a remote did not answer, or you stopped the command. Give it again. |

The other commands end with 0 when it is done, 1 when it is refused, 2 when they cannot be carried out as given, and 3
when the server cannot be reached. With `--json` each prints its answer as JSON, and a refusal as
`{"error": {"code": …, "message": …}}`. The [API](api.md#proposals-of-candidates) explains the keys.

## When it does not go on

| Message | What to do |
|---|---|
| `Candidate … did not pass its last check here. …` | See what broke with the command that it names. Only what passed is proposed. |
| `No candidate that was proposed begins with …` | Propose it first: `yw candidate propose <id>`. |
| `The project's settings name no recipient 'Production'; they name 'production'.` | Write `recipient` in `release.toml` as the settings do and check the candidate again, or ask an admin to add the recipient. |
| `Candidate … has another proposal by now: … took the place of …` | Look at the new one with `yw candidate proposal <id>`. When it is right, name its number, or leave `--proposal` out. |
| `It is not approved; who may: alice.` | Ask one of those it names. |
| `The proposal of candidate … is over: …` | It was declined, taken back or its publication failed. `yw candidate proposal <id>` shows why. When it is right after all, propose it again. |
| `Candidate … is not what the project would let out now, …` | A line for each thing that moved stands below. Check the changes again, and propose what they make. |
| `The program, its settings or the names of its variables are not those that were approved: …` | Put them back. When the new ones are right, have the proposal withdrawn and propose the candidate again. |
| `… approved it and may not do that any more: somebody else has to approve it; who may: …` | Ask one of those it names. |
| `Candidates of this project go to 'production', and 'Production' is only another way to write that: …` | Write `recipient` in `release.toml` as it is written there and check the candidate again. When `[[recipients]]` has the other name, an admin writes it there in the same way. |
| `Another candidate was published to this recipient, or failed there, after this one was proposed: …` | Have the proposal withdrawn and propose the candidate again, so that whoever approves sees the way back as it is. |
| `Candidate … was not checked on this machine, …` | Publish from the machine that checked it, or [check it here](#set-up-releases-that-stay-approved). |
| `The publication of candidate … is under way, …` | `yw candidate remove` leaves alone what a publication needs. Publish the candidate to its end first, or [give it up](#give-a-publication-up). |
| `What was approved is not what this machine checked as candidate …` | The record on this machine and the proposal disagree. Have the proposal withdrawn, check the candidate again and propose it from here. |
| `… publishes candidate … to this recipient, on …, since …` | Wait for that person, or ask them. When it is your own command that crashed, give it again after 2 minutes. |
| `Candidate … began to be published to this recipient, and its end is not known: …` | Publish the candidate that it names to its end, or [give it up](#give-a-publication-up). |
| `The program refused to publish candidate …, and nothing was done: …` | The words are the program's. The candidate stays approved: put it right and give the same command. |
| `Whether candidate … reached production is not known. …` | Give the same command again. When it says so each time, look at the recipient. |

What the program was asked and what it answered is on the machine that published, in `publications/<key>/calls` beside
the [records of the candidates](releases.md#go-on-after-a-check). `request-3` is a request, `publish-3` or `published-3`
the answer to it, and the file with the next number what was printed on standard error. The message of a failed call
names the files. yw writes no value of a variable there, and deletes none of these files.
