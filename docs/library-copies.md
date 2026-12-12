# Desktop library copies

## Archive with originals

Choose **File → Archive Library with Originals…** and select the destination volume or folder. The operation creates a new timestamped folder there. Open its **Library** subfolder to work with the copy. The active library stays open and its paths are unchanged. The CLI equivalent for a closed library is `lightcraft-cli archive LIBRARY DESTINATION_FOLDER`. It prints a JSON report with the new path, file counts and bytes. It replays the source journal in memory, so a format upgrade on the copy does not rewrite the source.

The archive includes the catalog at the time the job starts, independent edits and history, albums, original pairs, presets, preferences, imported DCP and cube profiles, and referenced originals including those in Recently Deleted. Virtual copies share one physical file. Each source folder gets a numbered folder under `Originals`. This keeps same-named files apart while keeping stem and full-name XMP files beside the originals. Browsing a Local folder does not opt its files into the archive. The report counts Local records whose external files stay in place. Thumbnails and smart previews can be regenerated.

The worker checks for cancellation while streaming, reads the new files back, checks imported content hashes when available, then reopens the copied catalog before publishing it. A missing or changed original, a symbolic link in place of a file, unreadable library settings or a verification failure stops the job. The activity stack shows progress and offers cancellation. If the machine loses power, a folder marked `.incomplete` may remain. Only the final **Library** folder is ready to open. Leave it at the chosen destination because its catalog contains absolute paths. The manifest records sizes and 128-bit checksums at creation time. These detect accidental damage and do not authenticate an untrusted source. Editing the copy naturally changes those checksums.

Tests use procedurally generated PNGs and synthetic sidecar text created in temporary directories. They cover disconnecting the original folders, opening and editing the copy, virtual copies, filename collisions, missing and changed originals, and cancellation.

## Catalog backup and restore

Use **File → Back Up Library…** for a smaller desktop backup. Choose a parent folder. Keep the entire timestamped folder together. Its **Backup** subfolder holds a sealed snapshot of the catalog, presets, preferences, view settings, imported color profiles and a manifest. The backup can finish with offline photo volumes. It excludes originals, sidecars, previews and caches. Keep the originals separately, including any imported into the source library’s own Originals folder.

Use **File → Restore Library from Backup…**, choose the **Backup** subfolder, then select a destination parent. Open the new **Library** subfolder when ready. The source backup and current library remain in place. The restore checks file names, lengths and checksums, replays the captured catalog in memory and relocates the copied profiles. Original references still point to their saved paths. Reconnect the original drive or locate missing photos before exporting. Use only backups you trust.

For headless operation use `lightcraft-cli backup LIBRARY DESTINATION_FOLDER` and `lightcraft-cli restore BACKUP DESTINATION_FOLDER`. Both report the created path in JSON. The browser host retains its own backup and restore services. Its storage format is separate.

Additional tests generate an identity color cube in memory. They move the backup with the originals offline, verify isolation from subsequent edits and reject damaged or unexpected payloads.
