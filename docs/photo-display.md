# High-precision photo display

## HDR on macOS

Enable HDR editing for the current photo, open Detail View and choose **View → Photo Display → HDR Photo Display**. The option applies to the current session. The regular interface and preview remain available throughout. On other platforms this option reports that the native layer is unavailable. Set `LIGHTCRAFT_HDR_DISPLAY=0` to disable HDR presentation.

The desktop asks the same develop pipeline used for HDR output for a linear Display P3 rendition. A dedicated Metal layer receives RGBA16Float pixels with extended linear P3 color management. The screen's current headroom sets the limit. When a highlight exceeds that limit, all three channels scale together to keep its hue. The implementation follows Apple's [EDR presentation guidance](https://developer.apple.com/documentation/metal/performing-your-own-tone-mapping) and [supported surface formats](https://developer.apple.com/documentation/quartzcore/cametallayer/pixelformat).

Only a settled, unobstructed single image is eligible. During edits, comparisons, tool overlays, popups, soft proofing and unsupported views the ordinary preview is visible. When zooming, hide the on-image navigator for a high-depth region. The system handles display conversion on the native layer. The regular display profile and proof preview still use their existing path. Screenshots captured inside the app use the ordinary canvas.

Send the desktop command `view.hdrDisplay` with `enabled` set to true or false. Query `view.displayStatus` after rendering. The result distinguishes `requested` from `presented` and reports `headroom` and a fallback `reason`. An available native host alone says nothing about the screen's current brightness range.

Tests use the library's own generated scene and procedural pixel rows. They check linear values above display white, the hue of highlights, invalid buffers and an upload to an actual Metal drawable. The desktop test on a screen without available HDR headroom exercised the SDR fallback. Luminance and color reproduction on an HDR display still require physical verification.

## 10-bit Display P3 on macOS

Choose **View → Photo Display → 10-bit P3 Photo Display** or send `view.p3Display` with `enabled` set to true. The standard-range rendition is computed with encoded 16-bit Display P3 channels. They are rounded directly to the 10-bit RGB fields of a Metal RGB10A2Unorm texture, labeled with the system Display P3 color space. This option and the extended linear HDR layer are mutually exclusive. The HDR opt-out does not disable the P3 option.

`view.displayStatus` reports `p3` under `presented` when the frame was delivered through this layer. Core Animation converts it for the actual monitor. A ten-bit application surface cannot certify the panel, cable or compositor bit depth.

The desktop check used a generated demo photo and verified transitions from P3 to ordinary soft proofing, back to P3 and finally back to the ordinary canvas. Additional tests pack two samples below an eight-bit step, upload the result to a native drawable and reject a mismatched texture format.

## HEIF input

With the optional HEIF feature enabled, LightCraft uses a usable RGB camera profile first. When the profile is absent, malformed, incompatible or cannot be transformed, the decoder reads the container color description. The shared Rust PQ and HLG transfer functions convert encoded RGB to linear light before resizing. The container's supported primaries are retained. Unknown HDR primaries produce a visible unsupported-color error. The alpha channel, integer source depth and orientation handling remain independent.

The transfer codes follow [ITU-T H.273](https://www.itu.int/rec/T-REC-H.273/en). A linear value of one corresponds to [BT.2408 reference white](https://www.itu.int/dms_pub/itu-r/opb/rep/R-REP-BT.2408-7-2023-PDF-E.pdf) at 203 cd/m². HLG uses the shared 1000 cd/m² reference display model.

Tests build lossless ten-bit HEIC files in memory with the existing craft-heif test encoder, using original neutral bars. They check reference white and above-white highlights at full and reduced size. Additional generated samples check non-neutral HLG, P3, malformed and valid ICC profiles, and straight alpha. A real-camera capture and calibrated HDR screen remain separate acceptance checks.
