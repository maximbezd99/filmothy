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

## Timelines (`check` in tests/timelines.rs, after each of up to 23 random batches of edits; also evals/timeline.rs and evals/agent_timeline.rs)

| Rule | Status |
|---|---|
| Track and clip ids are unique in a timeline. | Tested |
| Every clip starts and ends on a frame, starts at 0 or later, and is at least one frame long. | Tested. Counterexamples, fixed: a picture or title kept a nonzero in-point after a split or an overwrite; inserting and closing gaps moved clips by sums that weren't on frames; a one-frame clip was refused as shorter than a frame (0.033333 < 1/30); snapping a clip's start and length separately could leave its end a frame off its neighbour's start (`regression_ripple_by_a_length_off_the_frames`). Ends are now rounded, not lengths. |
| Clips on a track are in order and never share a frame. | Tested. Counterexamples, fixed: overlaps were judged to a microsecond, so clips meeting a microsecond apart (on the same frame) were refused; changing 24 to 60 fps moved two clips that met between two of the new frames to different frames (`regression_frame_rate_change_keeps_clips_that_met_together`). Times are now compared within a quarter of a frame, and a frame rate change rounds frame numbers, not seconds. |
| A clip is on a track of its kind: videos, pictures and titles on video tracks, sounds on audio tracks. | Tested |
| A video or sound clip never plays past its source's end. | Tested. Counterexample, fixed: a clip taking the rest of a sound from an in-point off the frames ended past it; such lengths are now rounded down to a frame. |
| An edit that's refused changes nothing, and says so; one that isn't goes up one revision. | Tested |
| What an edit changed is said (`changes`): nothing when nothing changed, and every clip that was added, removed, moved, trimmed or changed is named. | Tested, after every random batch. |
| A clip said by its place on its track (`V1#2`, `V1#-1`) or by a moment (`V1@4.5`) is that clip; a track said by its place (`0`) is that track. | Tested (`handles_and_swaps_do_what_they_say`, `edits_say_clips_and_tracks_any_way`). |
| Swapping two clips on a track puts the later one where the earlier began and ends the earlier one where the later ended; what's between moves by the difference in their lengths; nothing else moves, and every clip keeps its length. | Tested |
| A ripple trim (`update_clip` with `ripple`) moves exactly the clips after it on its track, by as much as its end moved. `move_clips` with `to` starts the first of them there. | Tested |
| Going back to a revision (`revert_to`) makes the timeline what it was then, as a new revision. | Tested (tests/api/timelines.test.js; evals/agent_timeline.rs). Only revisions made through the app since it started are kept (about the last 50 of the last 16 timelines changed); others are refused, saying which are kept. |
| Every refused edit says which it was (`edit 2 (move_clips)`), why, and what would work instead: the ids, names or places there are, how far it could go, the free time, the gaps. | Measured (evals/agent_timeline.rs): 19 of 19 deliberately wrong edits. |
| A timeline written back whole (`PUT`) is the same timeline, and every timeline can be rendered. | Tested |
| Frame n of a render is the moment n/fps. A video shows its last frame at or before that moment. | Measured (evals/timeline.rs): of 150 exported frames, none wrong; the frame API agrees on all 13 stills checked; the preview's live stream has every frame right, from the start and from the middle, and its sound in place within 10 ms (evals/timeline.rs); played in the browser, each frame shown is the server's for its moment, through the cuts (tests/ui/timeline-play.js). |
| A sound starts with the picture it belongs to. | Measured: a flash and its beep land in the same frame (0 ms apart, 0 ms off where they were put). |
| A frame is put together the same way wherever it's shown: the export, the preview's stream and the frame API share one path (in YUV, BT.709). | Measured (evals/timeline.rs): export and frame API agree (57 dB on numbered frames, 41.8 dB in colour with a picture and a title over video). Against the RGB path before it (one-off, 7 frames of evals/preview.rs's timeline at 1280 px): 38 to 44 dB; what differs is colour at the edges of what's drawn over video (halved, as the exported video always had it) and video made smaller with bilinear rather than bicubic (47 dB apart). |
| Playing the preview costs the server a bounded share of its CPU and memory, and the stream stays ahead of playback. | Measured (evals/preview.rs, two 1080p videos cut together with a picture and a title over them, 1280 px): 1 to 1.2 CPU seconds for each second played from the start (was 2.8 to 4.1), at most 2.5 cores at once in the first 5 s (was 7.6 to 10), never stalled; the server holds 43 MB while streaming (was 136 to 150), and 40 to 44 MB more than idle after 30 streams were started and dropped (was 510 to 577), with no ffmpeg left running. Readers kept for the frame API are let go of after 15 s unused. |
| Played in the browser, the preview's sound is where it is on the timeline, and stays so. | Measured. The server's sound stream, asked for from anywhere (the start, part way into a clip, at a cut, on a beep), has each beep at its moment to within 0.5 ms and whole from its first sample (tests/api/timeline-sync.test.js); counterexample, fixed: sound read from part way into a file came in silent or faint for its first 5 to 10 ms (compressed sound needs the piece before), so every clip not from its start, and every stream made again part way, dipped there; it's now decoded from 0.1 s before. Every stream of it starts on one grid of whole AAC frames (1024 samples) from the timeline's start (tested there too); counterexample, fixed: a stream made again part way (a track muted) started wherever it was asked from, so where the browser went over to it, part of one frame lay over another, and the sound was out by that much, 5 to 19 ms, till the next jump, in about half of all tries. In the browser, a minute played through cuts, a track muted (its sound made again) and a jump: each beep heard within 2 ms of where the video itself, played by the browser, has it on its clock (0 to 1 ms; now and then a beep alone, its neighbours right, measured 3 to 5 ms late, a hitch in the measuring); as seen, each beep with its flash within 45 ms of the video itself, and no drift within a stream (tests/ui/timeline-sync.js). Picture and sound are one video, so the browser keeps them together; which frame it shows at each refresh can differ by a fraction of a frame from one stream to the next, as for any video. |
| A change made while the preview plays (a track muted, hidden, turned up or down, a clip moved, by you or the assistant) is seen and heard from the moment it was made: the playhead stops there till it's come, then goes on; nothing from before the change is seen or heard after it. | Measured (tests/ui/timeline-live.js): it stops within 0.1 s of the click (about 20 ms, 0.02 s of the timeline on; up to 55 ms with the machine busy), never going back; the part changed alone is made again, from the frame it stopped at; it goes on when 0.25 s of that has come (a mute about 0.15 to 0.25 s after the click, a track hidden about 0.25 s), from there, without waiting after; the muted tone is never heard again and the hidden track never seen again from the first frame on. Counterexample, fixed: what the browser had read ahead already played on after the change (a tone heard, three frames of the hidden track seen), though it had been taken out of what's there; it's now let go of by a seek to where it stopped before it goes on. And: the browser may have shown a frame past where its clock stopped; going on from the clock went one frame back (under load); it now goes on from the frame on screen. Before: it played on through a change, which was seen or heard about 0.35 s later. |
| The preview's picture is made as large as it's shown (the board's zoom included), as far as the way to the server keeps up, or, chosen Full, as exported whatever the way; the bar says which, at what size and why. | Tested (tests/ui/timeline-play.js, timeline-net.js, tests/api/timeline-live.test.js): zoomed in while it plays, made as large as it's shown within 2.5 s; zoomed out, smaller, never waiting; on a slow link, smaller till it plays on without waiting; Full chosen while it plays, both parts made as exported from just ahead, never waiting, and kept for next time; asked as exported, the stream is the timeline's own size, larger than 1080p too (its H.264 level said so). Counterexamples, fixed: a zoom while it played wasn't seen till the next try at larger (20 s on); the view made smaller capped what the way was thought to carry. |
| Made smaller, nothing that's come is thrown away. | Tested (tests/ui/timeline-play.js): zoomed out while it plays, the smaller pictures are asked for from where what's there runs out. Counterexample, fixed: played on with 20 s there at 640 after another preview had found the way slow, all but a moment of it was asked for again at 320. |
| The mix never goes past full scale: where it would, it's turned down, not cut off; and the levels check says so. | Tested (tests/api/timeline-mix.test.js): two loud tracks together, in the preview's mix, peak between 0.85 and 1 with no flat tops. The export's mix runs the same limiter (ceiling 0.98, release 0.15 s). |
| Moving the playhead while stopped or paused shows a frame at once once it's been moved about in: no veil. | Tested (tests/ui/timeline-play.js): paused within what the stream has, the video's own frame; stopped, the frames a step either side of the playhead are kept, and a frame within a second of anywhere along the timeline, shown at once till the playhead's own comes. Frames are kept by what's in them (so an edit loses only the ones it changes), at most 600 and 32 MB, and fetched ahead two at a time, only while stopped. |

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
