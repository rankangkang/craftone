# Library organization

## Sorting

Both the View menu and the bottom toolbar send the same keys to `library.sort`. Use `ascending` to control direction. Ties are broken by case-insensitive filename, then photo ID. An existing selection stays on its photo.

`flag` puts picks first, followed by unflagged photos and then rejections in descending order. Reversing it brings rejections to the front. Updating the flag changes the position unless the view is held.

`colorLabel` follows the palette from red through purple, with unlabeled photos first in ascending order. Renaming a label leaves the order unchanged.

`extension` compares the last filename extension without regard to case. Files without extensions come first in ascending order. The format reported by a decoder does not affect this key.
