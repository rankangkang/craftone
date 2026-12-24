# RAW and JPEG originals

The association belongs to the catalog. Both files stay independently editable, searchable and exportable. Flags, ratings, history, virtual copies and stacks keep their own semantics. A file rename keeps the link by ID. A photo in Recently Deleted retains the relationship. Permanent removal clears it on both sides, and undo restores it.

Import considers each new original and ordinary promotion from Local alongside the library entries in the same folder. The file stem ignores case. Only one RAW and one decoded JPEG may share that stem. Virtual copies, Local records and deleted files are excluded. Existing links are never displaced. Conflicting known capture times, camera names, serial numbers, ISO, focal lengths, apertures or exposure times block automatic matching. Missing fields can leave coincidentally named files indistinguishable. Check the result before relying on it. Automatic pairing uses the stored names after copying or renaming. An already established link is kept if another similarly named original arrives in a later batch.

Use **Find matching RAW or JPEG** in Info to check an existing original. Automation can call `photo.autoPair` with `{"ids":[1,2],"preview":true}` to inspect possible matches across the whole library, then omit `preview` to recompute and apply. The import report lists new links under `paired` as pairs of RAW and JPEG IDs. Undoing an import removes its new links in the same step.

Format 15 stores reciprocal original IDs and journals the association. Reopening an older format uses the normal upgrade path. Keep a backup before switching builds. Coverage uses original, procedurally constructed catalog records and simulated file probes. No camera files or third-party fixtures are required.

## Review and manual changes

Select a RAW and a JPEG together, open Info and use **Compare originals**. The panel shows the capture details and warns about differences. **Pair originals** can link renamed files or files in separate folders. A mismatch requires an explicit override. To remove a link, open either side and choose **Unpair originals**. Recently Deleted partners are identified before attempting to display them.

Use `photo.pairInfo` with one ID to read the partner and check for conflicting capture metadata. Use `photo.pairOriginals` with two IDs in either order and `preview` set to true to check a proposed pair. If needed, review the discrepancy and pass `confirmMismatch` set to true to commit it. The command refuses to displace an existing partner. `photo.unpairOriginals` accepts the two IDs together so a stale request cannot remove a later association.
