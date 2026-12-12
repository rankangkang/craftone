# Library organization

## Sorting

Both the View menu and the bottom toolbar send the same keys to `library.sort`. Use `ascending` to control direction. Ties are broken by case-insensitive filename, then photo ID. An existing selection stays on its photo.

`flag` puts picks first, followed by unflagged photos and then rejections in descending order. Reversing it brings rejections to the front. Updating the flag changes the position unless the view is held.

`colorLabel` follows the palette from red through purple, with unlabeled photos first in ascending order. Renaming a label leaves the order unchanged.

`extension` compares the last filename extension without regard to case. Files without extensions come first in ascending order. The format reported by a decoder does not affect this key.

`fileModified` orders the last modification times observed on disk during import or Reload. Photos with unknown times stay last in either direction. Reload files imported before format 17 to populate this field. It is independent of `editDate`, which tracks catalog edits. Stored times follow the library’s local ISO date convention.

`aspectRatio` uses the upright original width and height recorded by the import probe. Cropping and subsequent rotation edits leave the sort order unchanged. Portraits precede squares and landscapes in ascending order. Missing dimensions always go last.

## Virtual copies

Plain text search includes virtual copy names. Use `copyname:"proof print"` to match only copy names. `copy:true` still selects virtual copies and `file:` still searches the physical filename.

Open a version or history row's context menu to create a virtual copy at that point. `photo.virtualCopy` takes a single source photo with either `historyIndex` or `versionIndex` from `history.list` (zero-based). The new copy starts a fresh history with the saved settings. The source remains selected, keeping its edit, versions and history cursor untouched.

Use **Rename Virtual Copy…** in Info or the grid menu. `photo.renameCopy` takes one copy ID and a nonempty name. Only the display name changes. Its shared file, stack position and edits are retained. Search updates immediately and the operation can be undone.

## Earlier edits

Moving the history cursor keeps the forward steps available as before. Editing from an older point moves the displaced steps into **Earlier Edits** below History. Choosing one applies it as a new edit. The active history and Earlier Edits each keep the 200 most recent steps. Clear History clears both lists and can be undone. Virtual copies start with their own history.

`history.list` returns `earlierEdits` in saved order. Pass a zero-based index to `history.restoreEarlier` for the active photo. The archive is stored with the photo, including shared mask data.

## Compare stacks

Select a stacked photo and choose **View → Stacks → Compare Stack** or use the grid menu. Stepping through candidates stays within that stack. Use **Next Stack** and **Previous Stack** to visit stacks in grid order. Only groups with at least two members in the current view qualify. The compare controls include members hidden by collapsing a stack while respecting the album and filters. **Finish Stack Comparison** or Escape returns to the grid, selecting the active member if visible or the stack's visible representative. No stack is permanently expanded.

The headless query `stack.review` accepts an optional photo ID and a direction of `current`, `previous` or `next`. It returns the matching IDs in stack order and reports available neighbors. UI commands are `view.compareStack`, `compare.previousStack`, `compare.nextStack` and `compare.finishStack`.

## Review rejected photos

**Photo → Remove Rejected Photos…** lists rejected library records in the current source and filter, including eligible members of collapsed stacks. Check the names, copy names and collapsed indicators before confirming. The whole operation moves the records to Recently Deleted in one undoable step. It never moves or deletes physical files. Local browsing records and records already deleted are excluded.

Automation first calls `library.reviewRejected` and presents its `photos`, `count` and `hidden` values for review. Pass the returned `token` and complete `ids` array with `confirm` set to true to `library.removeRejected`. A change to the view or flags invalidates the review. Recheck before retrying.
