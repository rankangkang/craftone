# Multiple outputs

Choose **File → Export Multiple Sizes and Formats…**. Select one destination and configure each output in a separate subfolder. Long edge 0 means full size. Each output has its own color space, JPEG quality where applicable, and location removal policy. A distinct subfolder for each specification keeps the files apart. JPEG, PNG and TIFF are supported. Choose a location you control. Existing files get distinct names.

The desktop task runs in the activity stack. Cancellation stops subsequent work and leaves files already written in place. The results list reports failures per file. For automation, send `app.export` a request like this one.

```json
{
  "dir": "exports",
  "ids": [1, 2],
  "variants": [
    {"subfolder": "Web", "format": "jpeg", "longEdge": 1600, "quality": 85, "removeLocation": true},
    {"subfolder": "Print", "format": "tiff", "longEdge": 0, "colorSpace": "displayP3"}
  ]
}
```

The optional `naming` field accepts the usual filename template. Use one literal directory component for each subfolder. Nested paths and duplicate names ignoring case are refused. Explicit photo IDs keep their order. A selection without explicit IDs follows grid order, including selected hidden members at the end. The result lists the photo ID, zero-based variant index and outcome for each attempted file.

The end-to-end tests export original procedural demo scenes, read the encoded files back, compare dimensions and embedded profiles, and exercise cancellation and invalid specifications.

## Reusable sets

Give the output list a name, then choose **Save output set**. Load a saved set to reuse or update the specifications. The current selection and destination stay separate. The set belongs to the library and travels with its backups. A set can be deleted without deleting any exported files.

Use `export.saveSet` with `name` and `variants`. An update requires `replace` set to true. Use `export.sets` to list sets and `export.deleteSet` with a name to remove one. To export by name, pass `variantSet` instead of `variants` to `app.export`. Invalid updates leave the saved version intact.

## Recovery after closing the app

In an on-disk desktop library choose **File → Export History…**. Reconnect the original destination, check the path and choose **Verify and resume**. Each job records the photo order, input signatures, output recipes and original folder inside the library. The last report describes a finished or cancelled run. A crash can leave no report or the previous report. Recovery always checks the files again.

For automation use `export.history`, then pass `app.export` the returned job ID as `resume` and the original `dir`. Each delivery has a receipt with the intended filename, length and content hash. Verified files are skipped. Missing or changed files are rendered with the usual unique-name policy. An altered file stays in place. Changes to source settings or metadata require a new export. Original files needed for rendering must be available. Where the library has a source hash, recovery checks it before rendering. These checks detect accidental changes, they do not authenticate untrusted libraries.

Recovery covers regular rendered folder batches and multiple outputs using unique filenames. Exact paths, original or sidecar copies, external watermark images, photo-service imports, destinations beside originals and nested or variable subfolders are excluded. Job records are local to the working library. Keep the export destination and its files separate from the library and its backups.

For folder destinations the desktop, CLI and headless host publish files with create-new semantics under the unique and skip policies. If another process creates the chosen filename between selection and publication, that file is preserved and the attempt reports an error. Recheck the job to choose another free name. Explicit single-file paths and the overwrite policy keep their replacement behavior.
