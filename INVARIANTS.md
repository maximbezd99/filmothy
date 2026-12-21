# What always holds

The board's implicit rules, written down, and how each is known to hold.

- **Proved:** checked by Kani for every input within the bounds given (`cargo kani --tests`, tests/proofs.rs).
- **Tested:** property-tested on random inputs and random histories of changes (`cargo test props`, tests/props.rs; tests/api/zones-agree.test.js). A failure found this way is replayed by a `regression_` test there, not kept as a seed.
- **Counterexample:** the rule was broken. The example and the fix are given.

## The board (`check` in tests/props.rs, after each of up to 60 random changes)

| Rule | Status |
|---|---|
| A board has at least one page. Every item and zone is on one of its pages. | Tested |
| Item ids are unique. | Tested. See also *Ids grow with time* below. |
| An item is at least 20 px wide. A font size is 6–400 px. | Tested. Counterexample, fixed: an undone (restored) item skipped both checks. |
| An item's tags are the board's tags, each once. | Tested. Counterexample, fixed: a restored item could carry the same tag twice. |
| An item's file is in the board folder and exists. | Tested. Counterexample, fixed: a restored item kept whatever path it was given (`../x/a.png`) while the file it checked was `images/a.png`. |
| A zone gives one of the board's tags and is at least 20×20. | Tested |
| No two tags share a name (ASCII case ignored). Names are trimmed and at most 40 characters. | Tested. Counterexample, fixed: two names that agree in their first 40 characters made two tags of one name, because the name was compared before it was cut short. Renaming a tag to an existing name was also allowed. |
| No two pages share a name. | Tested. A name cut to 60 characters could end in a space; it is now trimmed again. |
| Items that show one file are alike apart from where they are (id, page, x, y, w, z, font). | Tested |
| The index file on disk is the board, generations included. | Tested |

## What pages are sent

| Rule | Status |
|---|---|
| A page that only ever asks `?since=` has exactly what a page loading the whole board has, made anew from nothing. | Tested, after every kind of change (text edits on disk, keyframes and posters, generations landing, zones moved), plus a 400-item board on two pages. Counterexamples, fixed: an item that was not moved but whose other places changed was given the previous item's zone tags; a change to one place of a file didn't send its other places again (`regression_long_text_shown_then_moved_to_page`, `regression_zone_undo_page_then_show_on`). |
| The page and the server agree on which items each zone holds. | Tested against the page's own code from web/. Counterexample (a50a803, fixed earlier): a text ending in a line break was measured one line taller by the server. |
| What `/api/board` says of an item is what `/api/items/{id}` says. | Tested |
| A text changed by another program reaches open pages within a second (about 0.25 s: the folder is watched; a folder that can't be watched is looked through every second; a watched one every 30 s too, in case a change went untold). | Tested. Counterexample, fixed: such a change never bumped the revision, so pages were not told. |

## Pieces

| Rule | Status |
|---|---|
| A requested byte range is inside the file, first byte ≤ last, at most 4 MiB, and can't overflow. | Proved. Counterexample, fixed: Kani found `from + 4 MiB` overflowing for `from = 18446744073707454429`. |
| Reading MP4 boxes from any bytes never panics, and each box's contents lie inside what was read. | Proved (up to 24 bytes) |
| Recognising a video from its first bytes never panics, and only answers `mp4`/`mov` after `ftyp`. | Proved |
| Finding a web page's preview picture never panics, and finds the picture whatever surrounds it. | Tested. Counterexample, fixed: an `İ` before the tag made the found positions wrong, because lowercasing changes its length. |
| A file name made from anything is non-empty, at most 50 characters, has no path or leading dot, and is the same when made again. | Tested |
| A text's height ignores one trailing line break, and is positive and finite. | Tested |
| The search store, cut off anywhere by a crash, keeps everything before the cut, and what is added after can be read. | Tested (`regression_vector_store_cut_at_9`). Counterexample, fixed: new records were written after the partial bytes, so nothing after them could be read again. A store with a bad header was also kept and appended to. |
| Keyframes are in order, each once, inside the video. A blank frame is chosen only when its shot has nothing else. | Tested. Counterexample, fixed: a shot that faded in for more than 7 frames started with a blank keyframe. Videos already done keep their keyframes until they are taken again. |
| A free spot in a zone lies inside the zone. | Fixed by reading the code, not tested: rounding could put an item up to 0.5 px past the zone's edge. |
| Shrinking a frame for comparison never indexes out of bounds or divides by zero, and each cell lies between its darkest and brightest pixel. | Proved for three fixed shapes (a coarser grid, a finer grid, an uneven one) with any pixel values. The width and height must be at least 1. The decoder ensures this. |
| Reading a video track's size never panics. | Holds by construction: it only uses checked `.get` slicing. Kani could not finish it within its bounds. The box parsing beneath it is proved. |

## Known and left as they are

| Rule | Status |
|---|---|
| Ids grow with time, so the "original" of several places is the oldest id. | Holds while the clock goes forward. Counterexample: if the system clock is set back, a newer place can count as the original. Also if 65,536 ids are made in one nanosecond (not possible in practice). |
| A file is seen as changed when its size or modification time changes. | On filesystems that keep times to 1–2 s (FAT32, some network drives), a same-length edit within that time looks unchanged. Mitigated: texts modified in the last 3 s are re-read by the folder scan. |
