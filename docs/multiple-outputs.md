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
