# Using Git Rustle

## Browse and compare commits

Pass a repository or any directory inside it on the command line. Use
`--no-cache` to skip persistent cache reads and writes for that session. Outside
a repository, the welcome screen lists recent projects and offers a folder picker.

## Find commands and switch repositories

Press **Ctrl+K** or click the keyboard icon in the title bar. Type part of
an action, a repository name or its path. The list adapts to the current view.
Use ↑ and ↓ to select a result, Enter to open it and Esc to return to where
you were typing. **Ctrl+P** limits the list to repositories and the folder
picker. **Ctrl+O** opens the picker directly.

| Shortcut | Action |
| --- | --- |
| Ctrl+1 / Ctrl+2 / Ctrl+3 | Git Graph / Branches / Stashes |
| Ctrl+4 | Return to pending changes, or HEAD in a clean checkout |
| Ctrl+, | Settings |
| ↑ / ↓ | Select an adjacent commit, branch or stash |
| Enter | Open a diff, locate a branch in the graph or inspect a stash |
| Ctrl+Enter in Branches | Review checkout of the selected branch |
| Ctrl+Enter in a commit field | Commit the checked files |
| F7 / Shift+F7 | Next / previous visible file in an unfiltered diff |
| F3 / Shift+F3 | Next / previous diff search match |

From **Repositories**, use **Resume** or Esc to return to your current checkout.

## Pin repositories to your workspace

The left sidebar shows your pinned checkouts as icons. Hover over the sidebar to
see their names. The expanded sidebar overlays the current view.

- Select **Repositories** (the grid icon near the bottom of the sidebar) to
  browse recent projects. **Open repository** opens the folder picker.
- Click the pin beside a recent repository’s close icon. In an open repository,
  hover over its name to reveal the pin. Click a filled pin to unpin.
- Select a sidebar icon to open its checkout. The expanded sidebar shows parent
  folder names for same-name checkouts. Hover over a repository for its full path.
- Click **+** at the top of the expanded sidebar to create a group. Click the
  folder icon beside a pinned checkout to move that checkout into a group or
  back to **Ungrouped**. Use **…** beside a group name to rename or remove it.
  Removing a group moves its pins to **Ungrouped**.

Pins and groups are saved across launches. Existing pins start in **Ungrouped**.
Unsubmitted commit drafts are kept per checkout while the window stays open.
In narrow windows, author and time are available in commit details.

## Inspect repository history

A clean repository opens at HEAD. If you have uncommitted changes, the graph
selects **Pending changes**. Click **HEAD** to return to the checked-out commit.

The graph adjusts its width to fit parallel branches near the top of history.
A chevron at the right edge marks a commit beyond the visible lanes. Drag the
divider before **Commit** to see more lanes. Double-click it to restore automatic
sizing.

Select a commit to see its message, author, parents, and changed files.
The highlight follows every parent and excludes commits already reachable
from any protected branch, including commits merged into it. Select a protected
commit explicitly to mark just that commit. Hovering never adds protected
commits to the highlight. Git Rustle checks GitHub and GitLab protection
rules in the background. When rules are unavailable or empty it uses `main`
and `master`. Without a matching branch it follows the available parents.

Double-click it for a side-by-side diff against its first parent. Ctrl+click
to select more commits and expand their details. With exactly two selected,
press Enter to compare them. **Compare with base…** shows what changed
since the selected commit and the base branch last shared an ancestor.

In **Diff**, pick a file in the tree on the right. Search results appear there
too. Drag the divider to resize the list. Drag to copy text from either side, or
double-click to select a line. Word wrap changes the display only. Switching
tabs keeps your place. Opening another comparison replaces the current diff.
See [syntax highlighting](syntax-highlighting.md) for supported formats and limits.

## Find a commit, branch, or line

Press Ctrl+F to search the current view. In the graph, an ordinary query searches
hashes, commit messages, authors, branch labels, and tags. Matching ignores case.
For a multiword query, all terms must match the same field, in any order.

| Example | Finds commits by |
| --- | --- |
| `f: Cargo.toml` | Changed path, including either name of a renamed file |
| `a: Morgan` | Author |
| `m: fix toolbar` | Words in the full commit message |
| `s: dd4d723` | Commit hash |

In **Branches**, search by branch name or latest commit author. In **Diff**,
search filenames or text from either version. Binary and unavailable files,
files over 8 MiB per side, and content beyond the 64 MiB index budget can only
match by filename. Escape clears the filter. In Diff, press Escape again to
return to the graph.

## Commit, discard, or stash changes

**Pending changes** lists staged, unstaged, and untracked files. Check whole
files to commit their current working contents, including any unstaged edits.
Unchecked files retain their index entries. Enter a commit message and, if you
want to commit on a new branch, a new branch name. Your draft survives opening
a diff or a failed commit. Use **View diff** to review the files and change
their checkboxes. Return with **Changes** or Esc to finish your message.
The commit button shows how many files will be included. The hint below it
explains what is missing if the button is disabled.

Pull requires a clean working tree. If you have pending changes, the pull
dialog lets you review them or start a stash. Pull again when you're ready.

To discard one file, right-click it, choose **Discard file**, then click the
confirmation. This restores both the index and working copy to HEAD, or removes
a new file. Undo can recover it. To set the whole change aside instead,
right-click **Pending changes** and choose **Stash changes…**. See
[stashes and recovery](git-operations.md#stashes).

## Restore work

Open **Stashes** with Ctrl+3 and select an entry to inspect its files.
Choose **Apply & keep…** to leave the stash available for another use.
**Apply & drop…** removes the stash after a successful application.

Use **History** in the status bar to see recoverable local operations.
**Undo** and **Redo** move one step. Choose **Restore…** on a specific
entry to review how many steps will change before continuing.

## Browse remote branches

Select a branch and use **Show in graph** to locate its tip or preview its remote
history without switching the working tree. **Check out…** opens a separate
review. **Actions** offers branch creation, integration and other operations
available for the selected branch.

Double-clicking a branch also opens its history. GitHub and GitLab previews
use read-only requests and leave your local
refs and working tree alone. If the server has moved since your last fetch,
a cloud badge marks its current tip and the ordinary remote badge marks your
locally fetched tip.

Press F5 to check local changes and the server tips for branches in the graph.
Ctrl+F5 also reloads the full branch and tag lists, provider details, and
stashes. Right-click a commit with a PR or MR badge to open its request online.

For a self-hosted project, select its Git remote, provider, and project path
under **Settings → Project**. Set the API URL and token under **GitHub** or
**GitLab**. These provider settings apply across projects for the Windows user.
Tokens are stored per API installation in Windows Credential Manager.

## Use AI tools

Install Codex CLI or Claude Code CLI on your PATH and sign in from a terminal.
In **Settings → AI**, choose the CLI and optionally set a model or edit the
prompts. The provider receives the source text included in each request.

| Action | What it does |
| --- | --- |
| **Auto-fill** | Drafts an editable commit message from checked files, including untracked files. |
| **Summarize all files with AI** | Summarizes diff hunks for the whole comparison, including filtered or unchecked files. Binary files contribute metadata. |
| **Resolve with AI** | Drafts a resolution for one conflicted text file. Review it before choosing **Save and mark resolved**. |
| **Merge into current branch with AI** or **Rebase current branch onto this with AI** | Starts the Git operation immediately, saves and stages AI resolutions, and continues automatically. Cancellation or failure leaves an in-progress conflict available in **Conflicts**. |

Use **Cancel AI** in the status bar to stop a request. Each CLI request times
out after five minutes. Summaries are subject to the model’s context limit.
Other requests have a 256 KiB input limit. Completed AI merges and rebases
appear in undo history.

## Update the app

Git Rustle checks for stable releases at startup. To check now, open
**Settings → General → Check for updates**. Choose **Update and restart** to
install an available version. The app verifies the download’s SHA-256 digest and
reopens the repository with your pending commit draft and file selections. Save
other forms first. If the executable directory is read-only, download the new
release manually.
