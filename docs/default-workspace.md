# Library and Develop

LightCraft opens a new library in a photo grid. The title bar identifies the library and switches between Library and Develop. Export stays at the right. Import is fixed below the Library shelf and moves into the title bar when the shelf is hidden. The sidebar button shows or hides the shelf for the current workspace. On platforms without native menus the menu button gives access to the full menu bar.

## Review a shoot

1. Use **Import Photos…**. In a wide window, check the candidate photos on the left and choose how to bring them in on the right. Review the selected count, existing files and copy destination before confirming.
2. In Library, use **Catalog**, **Folders** or **Keywords** on the left. The right inspector shows the active photo’s histogram, camera settings and metadata. Compare and Survey temporarily reclaim its space. Search and filters sit above the photos. Choose Text to search, Properties for ratings and flags or Metadata for camera filters. Shift-click adds or removes a row without closing the others. Clicking the only open row or choosing None suspends the filter until you select a row again. Hiding the filter bar leaves the results unchanged. The status line reports matching and selected counts. The contact sheet keeps filenames, file types and sequence numbers in the cell margins. If automatic grouping would average fewer than three photos per group, the contact sheet flows continuously. Choose a specific date grouping to keep those headings visible.
3. With the photo area focused, use **G** for the grid, **E** for a single photo, **C** to compare and **N** to survey. In Compare, swap the pair or make the candidate the new select. Both actions are also in the View menu when the toolbar is narrow. Use the stars and the three flag buttons (Pick, Unflag, Reject) below the photo, or press **0–5**. Auto Advance moves on after a rating. In Compare, it keeps the reference and steps the candidate. In a wide grid, use Picks, four stars and up, or Unrated alongside the search field. Clear Filters brings the whole source back. The View menu in the photo toolbar also includes the square grid, Reference and People. Use the slider on the lower toolbar to change the thumbnail size.
4. Press **D** or click **Develop** for the active photo. Click **Library** or press **Alt+L** (**Option+L** on macOS) to resume the prior view, source, filter, sorting and selection. When the active photo is unchanged the grid returns to its earlier scroll position. **E** specifically returns to Library Loupe.

### Selection and comparison

- Use **Focus review** to hide both shelves together and press it again to restore them. In a grid, stars, flags and labels apply to the selection. **Mixed** means at least one value differs. In Loupe, Compare, Survey and Develop those controls change only the active photo. To mark several photos together, return to the grid.
- Compare with multiple photos to step through the selection. The filmstrip and position readout follow that group in the current sort order. A Shift-click stays inside it. Toggle **Selected only** to browse the whole source or recover the group. With a single starting photo, Compare uses the source. Press **↑** to promote the candidate and advance. In Survey, **/** removes a photo from the selection without changing its flag or deleting it. Custom bindings take priority.
- Turn off **Link views** to pan the two photos separately. Re-enable it to move them together with their relative framing intact. Use **Fit** or **100%** to set both zoom levels.

## Adjust and synchronize

The title shows the active file and camera. The left shelf stacks Navigator, searchable Presets, Versions, History and Albums above the copy and paste controls. The right column keeps the histogram and capture settings above Adjust, Crop, Remove and Mask. White balance precedes exposure. Undo, Redo and Reset stay at the foot of the column while the controls scroll. The shelf folds automatically in narrow windows. **Tools** also provides the additional panels and the option to float the inspector or dock it beside the image again. **R** opens Crop. Existing keyboard customizations take precedence over workspace defaults.

- In the histogram, toggle the left eye for clipped shadows and the right eye for clipped highlights. Press **J** to clear active warnings or show both when off.
- Click a detail in **Navigator** to zoom to that point. Drag the outlined area to pan. Click the scale to switch between Fit and 100%. If the shelf or Navigator is closed, the overview appears on the photo when zoomed in.
- In **Presets**, click the star on a row to save or remove a favorite without applying the preset. Click the star beside the search field to show only favorites. Search matches preset and group names. Clearing the search restores the groups you had open.
- Open the browser beside **Profile** to compare two columns of previews. Hover to try a profile, click to apply it and keep using the global controls on the right. **Done** closes the browser.
- Use the side panel icon beside Curve, Color Mixer or Color Grading to keep it open while adjusting other settings. Click the title for inline editing.
- In Remove, **Review spots** lists location previews. Select a row or step between spots at 100%. Close the list to restore your original framing.
- Profiles and masks share a temporary column next to the photo. The preset shelf folds when the photo needs more space and returns when the column closes. Very narrow windows and custom panel layouts keep the tools in the inspector.
- Click a parameter's value to type. Return applies a valid number. For an invalid entry the track shows the allowed range. Correct the number or press Escape to discard it. Leaving an invalid entry preserves the previous value. Hold Shift during a drag for finer changes. Undo reverses a continuous drag in one step. Scroll over the controls to browse the inspector.
- Use Filmstrip or move to the lower edge of the photo to bring thumbnails over the canvas. Pin Filmstrip under View reserves space below the image. Fit, 100% and Before/After are available in the photo toolbar.
- With multiple photos selected, **Synchronize** shows the source, the number of other photos and the groups to copy. **Auto Sync** applies global adjustments to the selected photos. In Masking it updates linked copies that have no independent edits. Use Synchronize with Masking selected to create the links first. Repairs and red eye stay on the current photo. The status line describes the scope of the active tool. Merge preserves unrelated local edits. Preview local changes before choosing Replace, which can clear a group when the source is empty. Click it to limit subsequent edits to the current photo.
- Export opens a summary and pages for destination, file settings, resizing and effects, naming and presets. File Name previews up to four examples as you type, before resolving name conflicts. Compression is under File Format. The confirmation button stays outside the scrolling form. On desktop, **Check files** previews naming conflicts and source availability. Choose a count to isolate renumbered, overwritten, skipped or failed items. Choose All to review the complete batch. Refresh after external changes. The check does not encode images or test write access. Last export includes individual file errors when a batch partially succeeds.

## Refine a local adjustment

Choose **Masking** and a tool. The column next to the photo holds the mask list, selection tools and overlay settings. The right inspector adjusts the selected mask. Use **+** for the full tool list or start a brush, gradient or range selection from the shortcuts. A new gradient starts with an editable shape. Drag on the photo to place it, or grab one of its existing handles. For a radial gradient drag from its centre, then move the body, resize an edge, turn the outer handle or adjust Feather.

- Click a thumbnail to select a mask. The buttons below the list show its components in order. Hover over a component to preview its region and operation without changing the mask. Click one to isolate its handles or continue painting or sampling it. Select it again or click **All** to return to the whole mask. The adjustments apply to the combined area.
- **Add**, **Subtract** and **Intersect** combine a new component with the result so far. Erase takes paint out of the current brush. The component menu changes how the entire brush combines with the rest.
- The small black and white preview uses the render pipeline for gradients and ordinary brush strokes. A tool icon identifies selections that require source pixels or additional mattes. Use **O** for the overlay on the actual photo. Open the sliders beside the overlay controls for colour, opacity and pin options.
- The eye changes whether the mask affects the photo. Double-click a name to rename it. **Done** ends the current tool and returns to the preceding panel.

## Tools, settings and recovery

The ordinary menus retain file management, stacking, metadata, assisted culling, merges, print, contact sheets, slideshows, secondary display and library recovery. More opens keyboard shortcuts, settings and activity. Wide settings windows put the categories down the left of a searchable page. Narrow windows use wrapping category controls. Click the activity counter on the status line to inspect progress and cancel eligible tasks. In full screen, the task stack is movable. Web uses the browser file picker, downloadable outputs and a local database. [Web guide](web.md)

## Arrange the window

Drag the seam next to either shelf to resize it, or focus the seam and use the arrow keys. Double-click a seam to reset its width. Choose **More → Arrange Panels** to expose dock tabs and handles. Use **Done** to finish. Custom dock layouts retain their tabs. Library and Develop remember independent layouts. **More → Reset Panel Layout** restores the current layout.

## Implementation boundary

All three hosts select `LightcraftApp::new_workspace`. The headless host can run the same commands and inspect the [accessibility tree](control-protocol.md#default-photo-workspace). The UI keeps the return view, strip focus, draft ownership and panel geometry. No second catalog, edit stack, image cache or export implementation is created. Selection, ratings, adjustments, history and export continue through registered commands. The original tool surfaces share the inspector, canvas and controlled widgets. Neither an alternative UI picker nor a plug-in loader is exposed.

The new shell and its UI preferences are in `crates/ui-egui/src/workspace/`. The dock, preview scheduling, engine commands and catalog formats are shared with the original editor. [Command inventory](default-ui-inventory.tsv) · [Verification record](default-workspace-verification.md)
