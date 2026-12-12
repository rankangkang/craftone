# Library organization

## Sorting

Both the View menu and the bottom toolbar send the same keys to `library.sort`. Use `ascending` to control direction. Ties are broken by case-insensitive filename, then photo ID. An existing selection stays on its photo.

`flag` puts picks first, followed by unflagged photos and then rejections in descending order. Reversing it brings rejections to the front. Updating the flag changes the position unless the view is held.
