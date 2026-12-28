# Changelog

## 0.4.15

- Update now works. In 0.4.12 to 0.4.14, installing an update closed Continuity and then nothing happened, so you came back to the old version. Those versions cannot fix themselves, so install this one by downloading the setup file; updates after this one install from the banner. If an update ever fails again, Continuity says so when it reopens and points to the log.
- Error messages are readable. A long message used to be cut off at the edge of the banner with no way to copy it. The banner now shows the whole text, with Copy and Dismiss buttons.
- The vault sidebar follows changes made outside Continuity. Files you add, delete, or rename in Explorer show up right away.
- Move to Recycle Bin works. It used to do nothing. It now takes one click, and the file can be restored from the Recycle Bin.
- Opening a vault or folder when Continuity is not running opens one window instead of two.

## 0.4.14

- Notes you create and rename in a vault save again. Renaming or moving a note while it was open left Continuity pointing at an invalid path, so every save after that failed with "The filename, directory name, or volume label syntax is incorrect". Notes already stuck this way are repaired when you open Continuity after updating.
- The outline follows your headings as you type. A heading you added or edited while the outline was open used to stay missing until you collapsed the outline and opened it again. It now appears straight away, and the heading you are typing in no longer drops out of the list.
- Typing over a single letter in a heading no longer makes the heading lose its styling until your next edit.

## 0.4.13

- Typing no longer yanks the view when you have scrolled past the end of a note. With scroll-past-end on you can scroll until the last line sits near the top of the window; typing, deleting, or pressing Enter on a visible line used to snap the view back so the last line sat at the bottom of the window. The view now stays exactly where you parked it as long as the caret is on screen.
- Split panes stay where you left them. Clicking back and forth between two panes used to swap their scroll positions on the second round trip, because the pane you were leaving was remembered with the other pane's position. Each pane now comes back exactly as you left it, including after you scroll an unfocused pane with the mouse wheel.
- Clicking into a pane right after a split no longer shifts its text. A note with long wrapped paragraphs used to jump by however many extra wrapped rows the narrower pane added above the view.
- Switching panes or tabs from the keyboard (Alt+arrows, Ctrl+Tab, Ctrl+1 to 9) no longer drags the view back to the caret when you had scrolled away to read, and neither does saving, zooming, or changing a setting. The view follows the caret only when you actually type or move it.
- Going back to a tab after opening a new one with Ctrl+T returns to where you were in it instead of the top, and a tab dragged into another pane keeps its place.

## 0.4.12

- Continuity now updates itself. Shortly after launch, and then once a day, it checks GitHub Releases for a newer version and shows a banner with Update now, Release notes, and Skip this version. Update now downloads the release, verifies its checksum, closes Continuity through the normal save path, installs in place (the installer for MSI and winget installs, an executable swap for portable and standalone copies), and reopens. Check for updates in the command palette runs the check on demand; `[updates] check = false` turns the background check off.
- Pasted tables render cleanly. Rows with long links or logos no longer spill their raw source out below the table, and a logo image in a cell no longer leaves a stray `!` in front of the text.
- Ordered lists count items, not lines: pressing Enter after `4.` when `3.` has an indented sub-bullet now gives `5.`, not `6.`.

## 0.4.11

- Clicking back into a window or a split pane no longer jumps the view somewhere else. Whenever the window's layout was refreshed - clicking into a pane after a split or resize, resizing the window, toggling the sidebar - Continuity re-centred the view on the caret, so if you had scrolled away from the caret to read another part of the note, the view snapped back to wherever the caret happened to be (often the top or bottom of the document). The view now stays exactly where you left it; the caret only stays pinned in place when it is actually on screen.

## 0.4.10

- Continuity now runs on a clean Windows install with nothing else installed. Earlier builds silently depended on the Microsoft Visual C++ Redistributable, which most machines already have, so the app worked on developers' PCs but failed to start on a fresh Windows image (including winget's automated install check) with a "DLL not found" error. The runtime is now built into the executable.

## 0.4.9

- Indent guides now draw a rule at the first indent level. Previously a line indented once drew nothing, because a guide marked an *enclosing* parent and the body's own left edge was not treated as one - so a long run of singly-indented content looked exactly like unindented content once you had scrolled past its parent. The left edge is that content's parent, and it now gets a rule like every other level.
- Indent guides no longer break across a wrapped line. A soft-wrapped paragraph drew its guides only on its first visual row, so every long line punched a gap in the rules running down the page. The wrapped rows now carry the same guides as the row they continue.

## 0.4.8

- Opening multiple selected documents from Explorer now creates one new Continuity window with every selected document in its own tab.
- Dropping a document onto an open Continuity window now adds it as a tab in the pane under the drop point instead of opening another window.

## 0.4.7

- In a folder or vault, middle-clicking a file in the sidebar now opens it in a
  new tab, matching Ctrl+click. Handy for opening several notes in quick
  succession without losing your current one.
- The sidebar now highlights the file you're currently viewing. The highlight
  follows the focused tab as you switch between notes, and clears when the tab
  isn't a file inside the open folder.

## 0.4.6

- Fixed vault autosave dying "after a while" once a second window was open. Save
  confirmations were delivered on a channel shared by every window, so a second
  window could consume another window's save acknowledgement — leaving the
  first window believing a save was still in progress and quietly skipping all
  further autosaves for that note. Save results are now delivered only to the
  window that made the request. A watchdog also clears any acknowledgement that
  is ever lost, so autosave can no longer get permanently stuck for a note.

## 0.4.5

- Vaults now remember their open tabs. Closing a vault and reopening it — via
  the vault launcher, a desktop shortcut, or `--vault` — restores the same open
  files, the focused tab, and each tab's scroll position. The state is stored
  portably beside the vault in `.continuity/workspace.toml`, so it travels with
  the folder. Only files inside the vault are remembered; untitled scratch
  buffers are not.

## 0.4.4

- Fixed vault autosave silently wedging mid-session. Previously a save that was
  briefly refused — because a manual Ctrl+S raced the automatic save, or an
  external program (cloud sync, antivirus, backup) touched the file — could
  permanently stop autosave for that note with no visible prompt: the unsaved
  indicator stayed on and the file quietly stopped updating. Autosave now only
  pauses when the file genuinely still differs on disk (with the reload / keep
  mine / show diff banner), and resumes on its own once a transient conflict
  clears.

## 0.4.3

- Vault autosave now keeps the file on disk in sync more reliably. Closing a
  tab, closing the window, switching tabs/panes, or clicking away now exports
  every changed note under the vault first, instead of only the ones already
  waiting on the debounce timer, so the file no longer lags behind what you
  typed just before leaving.
- Closing a tab in an autosave vault no longer shows an "unsaved changes"
  prompt. Because autosave owns the file, closing simply writes the latest
  content and closes. The prompt still appears for untitled buffers and for a
  note whose autosave is paused by an unresolved external-change conflict.

## 0.4.2

- Files that change on disk outside continuity now stay in sync. Reopening or
  reloading a file that another program changed shows its current content
  instead of an old cached copy. If you have no unsaved edits it updates
  silently; if you do, you are prompted instead of losing either version.
- Saving can no longer silently overwrite a file that changed on disk behind
  your back. If the file changed since you opened it, the save is held and you
  get a banner with clickable Reload / Keep mine / Show diff buttons (Show diff
  opens a real line-by-line comparison), so an outside edit can't be lost.
- Reopening a file that is already open now jumps to its existing tab instead
  of opening a second window for it.
- Every theme now has its own distinct text-selection color, so selected text
  no longer looks the same as the current-line highlight, and the current-line
  highlight is more subtle. Applies to all 17 built-in themes.

