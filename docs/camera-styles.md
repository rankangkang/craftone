# Camera styles

The profile browser groups camera styles by make and lists the active camera's group first within that section. General styles work with any camera. A style is a creative approximation. Sensor calibration, the embedded preview fit and imported DCP processing are separate operations. A style occupies the existing profile slot. Switching to one replaces any selected LUT or DCP profile.

Use `cameraStyles.list` to see the groups, names, IDs, active make, favorite and current selection. Provide `make` to filter by manufacturer, or an empty string for the general group. Apply an ID through `develop.profile` with `amount` from 0 to 200. The history, presets, recent list and `profile.favorite` use that same ID. The recipe contributes tone, selected color bands and color grading only to the render plan. Amount zero leaves the base rendering unchanged. Switching profiles leaves the saved adjustment sliders intact.

The recipes use original settings. No manufacturer LUTs, proprietary assets or third-party preset files are embedded. Tests render procedurally generated scenes before and after switching and reopening. They check for a visible change and preserved edits. They do not measure similarity to a particular camera JPEG.

## FUJIFILM metadata group

The [X-T5 image quality guide](https://fujifilm-dsc.com/en/manual/x-t5/menu_shooting/image_quality_setting/) describes color, tone and filter behaviors. Our 20 interpretations include eleven color recipes, two monochrome renderings with clear, yellow, red and green variants, and a warm toned rendering. In a monochrome recipe, any positive amount selects grayscale. The strength controls filter contrast, toning and texture. Red darkens a blue sky more than yellow. Green separates foliage from red tones. These styles are available across camera models for creative use. They have not been fitted to manufacturer reference images.

## SONY metadata group

The [ILCE-7RM5 shooting guide](https://helpguide.sony.net/ilc/2230/v1/en/contents/TP0002911200.html) documents ten capture modes. The ten interpretations here range from gentle skin tones to higher contrast and matte rendering, with two monochrome treatments. The recipe changes after capture are independent of the existing camera model calibration. These are artistic approximations. The tests check for distinct results and reversibility, without asserting a color match to the camera.

## Capture mode detection

Import reads camera metadata using the existing TIFF and maker-note reader. Supported values come from the public [FUJIFILM tag table](https://exiftool.sourceforge.net/TagNames/FujiFilm.html) and [SONY tag table](https://exiftool.sourceforge.net/TagNames/Sony.html). For FUJIFILM, a monochrome filter in tag 0x1003 takes precedence over the base mode in 0x1401. For SONY, a known string in 0xb020 maps to one of the ten related styles. Unsupported values, missing fields and truncated notes produce no suggestion. No scene classifier is used.

The profile browser shows the match for a new import or a reloaded original. Choose **Apply approximate style** to use it. Automation reads the active photo's `detected` ID from `cameraStyles.list` and passes the ID to `develop.profile`. Identification alone preserves the current edit, including an imported sidecar profile. Catalog format 16 persists the suggestion. Tests use synthetic TIFF entries and an original, generated PNG. Verification with camera files from different firmware versions is pending.

## RAW compatibility checks

Use **Photo → Metadata → Check RAW Compatibility…** to inspect a selection. The activity row can stop between files. The resulting dialog offers **Copy redacted JSON**. Entries follow the first appearance of each distinct original path, including virtual copies only once. A cancellation returns a partial report with the total requested and completed rows. Use `camera.check` with `ids` for catalog automation, or `lightcraft-cli camera-check FILE...` to check files directly, including unsupported files that could not be imported.

The diagnostic attempts a full sensor decode and sample validation. It compares the header probe with decoded format, dimensions, samples per pixel, bit depth, mosaic, orientation, active area and crop. A usable embedded preview without a successful sensor decode is counted separately. A successful check says nothing about color accuracy. The JSON contains ordinal positions, outcomes, format, sensor dimensions, bit depth and a report-local camera model group number where available. Paths, file names, hashes, catalog IDs, free-form errors, camera metadata strings and GPS positions are excluded. The generated DNG and preview-only CR3 used in the tests come from the project's procedural fixtures.
