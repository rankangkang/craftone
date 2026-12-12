# Camera styles

The profile browser groups camera styles by make and lists the active camera's group first within that section. General styles work with any camera. A style is a creative approximation. Sensor calibration, the embedded preview fit and imported DCP processing are separate operations. A style occupies the existing profile slot. Switching to one replaces any selected LUT or DCP profile.

Use `cameraStyles.list` to see the groups, names, IDs, active make, favorite and current selection. Provide `make` to filter by manufacturer, or an empty string for the general group. Apply an ID through `develop.profile` with `amount` from 0 to 200. The history, presets, recent list and `profile.favorite` use that same ID. The recipe contributes tone, selected color bands and color grading only to the render plan. Amount zero leaves the base rendering unchanged. Switching profiles leaves the saved adjustment sliders intact.

The recipes use original settings. No manufacturer LUTs, proprietary assets or third-party preset files are embedded. Tests render procedurally generated scenes before and after switching and reopening. They check for a visible change and preserved edits. They do not measure similarity to a particular camera JPEG.
