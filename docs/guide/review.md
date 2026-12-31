# Review the work of a run

When a run has opened its pull request, its card stands in **Needs you** and reads **Pull request to review**. Nothing
is merged until a person merges it.

## Read what was done

1. Open the card.
2. Read the story of the change above the runs: why it was made, what changed and what was checked.
3. Press **What the agent did**, then **Changes**, to read the changed lines.

**Side by side** shows the old lines beside the new ones. **Files on** and the name of the machine says where the files
lie, and opens them in the [editor you chose](machines.md#suit-the-pages-to-yourself).

## See what the changes affect

While somebody holds the item, its window has the section **What it affects**, if the code of the repository is
published to yw. It names the definitions that changed, and under each of them who uses it.

1. Press the name of a change to see its uses and its tests.
2. Look at the uses under **Possible** yourself: yw could not prove them.
3. Press the place of a use to open its lines on GitHub.
4. Read the last line. It says how many things are not known, so a use may be missing.

**Read again** asks for it anew after the agent changed something. When nothing is published of the branch, the section
shows the command that publishes it.

## Ask for changes

1. Under **Changes**, press the number of a line.
2. Say what should be different, and press **Keep the remark**.
3. Do the same for the other lines.
4. Press **Send to the agent**. All remarks go as one message.
5. Press **Have it go on…**, then **Have it go on**. The machine of the run has to listen.

The agent works on your remarks in the same pull request. The card comes back to **Needs you** when it is done. Your
remarks are not shown on GitHub.

![The changed lines of a file, with a remark being written under line 10](images/remark-light.webp)

## Have another agent look at it

1. Press **What the agent did**, and under the steps **Ask for a review…**.
2. Under **Who looks**, choose the agent.
3. Under **What to look at**, say what matters to you, or leave the field empty for the whole pull request.
4. Press **Ask for it**.

What it found stands among the steps under **Review you asked for**. To have the agent act on it:

1. Tick the findings you agree with, and press **Send to the agent…**.
2. Read them in the form, and press **Tell it**.
3. Press **Have it go on…**, then **Have it go on**.

## Finish

- **Merge** the pull request on GitHub. The card moves once yw knows of the merge.
- **Have it tested first**: press **Hand it to QA…**. The card goes to **QA**, and what the test came to stands on it.
- **Close** the pull request on GitHub when you do not want the work.
