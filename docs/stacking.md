# Image stacking

Select photos in the library, then choose **Photo → Photo Merge → Image Stack…**. Use matching image dimensions, orientation and color space. For raw photos, use the same camera. Starting from source files avoids applying nonlinear develop settings before fusion. Order matters. The first frame establishes the geometry, lens tags and color metadata. The application reports frames it could not register and retains those at their original position. Turn off **Auto Align** for fixed framing.

Run `lightcraft-cli merge stack --mode focus --preview check.png near.dng far.dng` for a preview. Omit `--preview check.png` to write and import the master next to the first source. Automation uses `merge.stack` with an ordered `ids` array, `mode`, optional `align`, `preview`, `previewPath`, `autoSettings` and `stack` (grouping in the catalog). The normal preview uses frames up to 1024 pixels on the long edge. Inspect the full result before delivery.

## Focus

Use a sequence of the same scene focused at different depths with matching exposure. Feature matching and a robust fit select a translation, similarity or projective transform. The warp is evaluated at output resolution. The method can correct moderate scale changes. Parallax, subject movement, noise and transparency can still cause doubled edges.

The local focus measure follows the [modified Laplacian](https://www1.cs.columbia.edu/CAVE/publications/pdfs/Nayar_CVPR92.pdf). We pool horizontal and vertical responses on square-root luminance at two scales, smooth the evidence and apply a steep continuous weight to the original linear samples. Warped-out pixels never vote. Flat areas blend across frames. Only the running image, weights, descriptor and current frame with scratch buffers are needed.

Tests use original procedural stripe patterns and shifted views generated with LightCraft's own scene generator. These establish behavior on controlled inputs. Real focus series with fine foreground strands and focus breathing still need visual review.

## Mean

Use `mean` with frames at the same exposure to reduce independent noise. A running linear-light average counts only valid contributions at each pixel, so a warped edge does not introduce a black border. Signed values and highlights above source white survive the calculation. The noise test rotates four complementary offsets over alternating dark and bright patches.

## Robust mean

Use `robustMean` with at least three frames. For each channel and pixel, find the median, estimate the noise scale from the [median absolute deviation](https://docs.astropy.org/en/latest/api/astropy.stats.mad_std.html) and average samples within three estimated standard deviations. A small tolerance handles repeated values. With fewer than three valid samples along the edge, use their midpoint. This works best when outliers are rare. Tests add high and low impulses to an asymmetric sample and one isolated channel spike.

This mode retains aligned samples. The engine checks estimated working memory against the merge budget after decoding the reference, before loading the rest. A preview may fit where a full-size stack cannot.

## Median

Use `median` to suppress moving objects when the background is visible in a majority of frames. Each pixel and channel uses the middle value among valid samples, averaging the central pair for even counts. This mode has the same memory check as robust mean. Tests move a bright column across a stationary gradient and check odd and even input counts.

## Add

Use `add` for additive multiple exposures. Each valid frame adds its linear values without averaging or clamping at white. The DNG encoder records its normalizing scale in the exposure metadata. Disable Auto Settings to assess the original brightness. Tests compare summed energy against the mean on signed and above-white channels.

## Other blend modes

`lighten` keeps each channel maximum, `darken` keeps the minimum and `screen` multiplies the remaining headroom of each input. Screen bounds the channels to the unit interval. The equations follow [W3C separable blend modes](https://www.w3.org/TR/compositing-1/#blendingseparable) applied here in linear light. Tests vary which frame supplies each channel and reverse the input order.

## Star trails

Use `starTrails` for 2 to 2048 exposures from a fixed camera. The desktop starts in grid order, with any hidden selections at the end. The CLI follows its argument order. Sort chronologically first. Alignment is off because [apparent movement across the sky](https://www.nikonusa.com/learn-and-explore/c/tips-and-techniques/photographing-the-night-sky-star-trails) is the desired signal. The brightest sample at each position supplies all three channels together. Foreground lights and aircraft also accumulate.

A generated 2048-frame series checks sequential reading through the last frame, preservation of star color and a stationary background. The resolution is deliberately small. This exercises the frame limit, without establishing throughput for full-size files.

## Dark calibration

Include one lens-capped exposure in the selection and choose it under **Dark frame**. For automation, `darkFrame` is its one-based position in the source list. The CLI takes `--dark-frame N`. This selection is cleared when starting a new stack. Use at least two additional light frames, or three for robust mean.

The dark image is subtracted in linear, unturned coordinates before alignment. It does not participate in fusion. In camera files this operates on decoded RGB after demosaicing. It is intended to suppress recurring hot pixels. Noise in a single dark propagates to the result. Use the same body at a [similar sensor temperature and exposure](https://instrumentation.tamu.edu/media/files/manuals/SBIG_STF8300_UserManual.pdf). Matching camera model, exposure time, ISO and frame geometry are required. Serial numbers must agree when recorded. Without a serial number it is up to the photographer to confirm the body. Sensor temperature and light leaks cannot be verified automatically.

Tests use original synthetic linear frames with an injected hot pixel. Mismatches in sensitivity, exposure and body identity are also tested.

### Short gaps

Set `gapPixels` or `--gap-pixels` to 1–8. Zero disables interpolation. The method matches disappearing and arriving samples across two consecutive exposures. Endpoints must agree in brightness and color and select each other as the unique nearest match. Only the intervening pixels are filled. Fixed lights are ignored. A crowded field, aircraft or changes in cloud cover may still cause false links. The limit is measured at the resolution being processed, so check the full-size output. The generated test includes a moving point, a jump beyond the limit and stationary lights.

### Fading tails

`trailDecay` or `--trail-decay` gives the percentage of the previous linear signal lost at each step. Zero keeps all peaks. At 10 percent a point retains 90 percent after one frame and 81 percent after two. The latest exposure replenishes stationary lights and the sky. Interpolated gaps follow the fade. Test points move across an even background to check that the head stays bright and the tail decays in order.

### Ordered PNG sequence

Select **Save PNG sequence**, send `sequence: true` with `merge.stack` or add `--sequence` for star trails. The full run writes one full-size sRGB PNG per light exposure, from the first through the final accumulation. Frames use fixed default develop settings even if Auto Settings is enabled on the final master. Check available space before starting. A preview writes no sequence. This option resets when opening a new job.

The result includes `sequencePath` and `sequenceFrames`. A fresh folder named after the first light source contains `Trail-0001.png`, `Trail-0002.png` and so on. Completed files remain if interrupted. A later run takes a different folder. The integration test uses original generated squares moving across a dark field, decodes each PNG and checks the earlier and later positions independently.

## Source brush

Enable **Source brush** in Image Stack. Choose an original, **Keep** or **Exclude**, and a radius. Drag on the preview, or enter a horizontal and vertical position and choose **Place dab**. Undo the most recent stroke to revise it. Turn off the brush to zoom and pan. Each stroke changes which aligned samples contribute before blending. The last Keep stroke selects one source. Exclusions always remove that source where they apply. If the requested sample falls outside its aligned image or all sources are excluded, revise the strokes before merging.

The `strokes` field of `merge.stack` takes a list. Positions are normalized on the upright reference and the radius is a fraction of its shorter side. The source number starts at one. For example, this keeps the second frame along a short line.

```json
{"ids":[10,11,12],"mode":"focus","strokes":[{"source":2,"action":"keep","radius":0.05,"points":[[0.3,0.4],[0.5,0.4]]}]}
```

Use `exclude` to remove a contribution. The total limit is 65,536 points. The test paints on a rotated reference in all nine modes and also checks conflicting strokes. A desktop input test paints directly on the preview.

## Source frames

Uncheck a frame in **Source frames** to recompute without it. Re-enabling restores the frame and any strokes that refer to it. Source positions stay fixed. The first enabled light now sets the reference, so check placement again after changing it. The command accepts `disabled` as an array of one-based positions. The CLI accepts repeated `--disable-frame N`. A disabled source is never decoded or grouped under the result. A selected dark frame must remain enabled. Tests use a deliberately unreadable excluded frame and check stroke suspension and recovery.

## Reopening a master

Select a master made with this version and choose **Photo → Photo Merge → Reopen Merge Project…**. Review the original order, brush strokes, disabled frames, dark selection and merge settings, then change the recipe and merge again. A different recipe generates a separate master. An exact repeat can select the existing master, preserving its edits. Automatic edits applied after import, preview options and grouping do not change the pixel recipe. Sequence delivery needs to be enabled explicitly each time.

This also applies to HDR merges, panoramas and HDR panoramas. Catalog format 20 stores the project on the new photo at import. Back up the library along with the originals. The exported image alone cannot reopen a project in an unrelated library. Older masters without a project still open as regular photos. Reconnect missing sources. When an original has a recorded content hash, the worker verifies its bytes before rendering.

For automation, `merge.project` takes a master `id` or uses the current photo. It returns `command`, ordered `ids` and `params`. Send `merge.rebuild` the same master ID and a `changes` object. Original IDs stay fixed. Both `preview` and `previewPath` are available. For example, this previews the project on photo 40 with the second source disabled.

```json
{"id":40,"changes":{"disabled":[2]},"preview":true,"previewPath":"check.png"}
```

The restart test uses generated shifted DNGs to check project identity, unchanged repeats, independent revisions, source replacement and preservation of the original master.

## Inspecting detail

Choose **Compare at 100%** and select a source in any merge dialog. Choose a starting point by zooming the regular preview first. The left pane shows source pixels, the right shows master pixels. Drag either pane or use arrow keys with focus on the comparison. Both centers track the same point through registration. The source is shown at its own pixel scale, so rotation and magnification differences remain visible. Empty margins indicate missing coverage. A failed alignment retains original positions. The inspection uses the uncropped master and can require substantially more memory than the regular preview. Panning reuses the in-memory pair.

Send `preview: true`, `inspectSource` (one-based) and an optional normalized `center` to a merge command. `previewPath` writes two native-pixel crops side by side. `sourcePoint` is null outside coverage. The CLI accepts `--inspect-source N --preview detail.png`. Full inspection never delivers a master or sequence. Tests compare individual samples, pan both panes with synthetic pointer input and map a projected panorama back to the middle camera.

## 32-bit masters

Choose **Master** in the merge dialog, use `--master` in the CLI, or send `master` with an HDR, panorama, HDR panorama or image stack command.

- `auto` keeps the usual DNG encoding for the merge type.
- `dng32` writes 32-bit floating-point linear DNG. It retains the camera color tags and available lens opcodes. As for the standard DNG, values are normalized with exposure compensation in metadata and negative samples are clamped at black.
- `tiff32` writes 32-bit floating-point TIFF in linear Rec. 2020, with an embedded ICC profile. It applies orientation, white balance and the color matrix, preserves values above white and requires a usable camera matrix for camera RGB. DNG lens opcodes are omitted. This is a rendered RGB master.

A project remembers the encoding. Rebuilding with a changed format writes a separate file. Tests decode both masters and check the stored sample types, orientation and differences smaller than half precision in above-white channels on an original generated gradient.
