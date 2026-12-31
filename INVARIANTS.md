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
| A character never holds two features that can't go together: the one chosen last stays. Chosen at random, it has every basic one. | Tested, on 60 random ones (tests/api/characters.test.js) |
| Everything the catalogue points at is in it, and every item has a picture. The views of a sheet format fill it. | Tested (tests/api/characters.test.js) |
| A style or format changes nothing in a prompt about who the character is. | Tested, for every format and both styles (tests/api/characters.test.js) |
| A character's style and format are ones there are: a change that would leave it without is refused, and nothing is written. A style of the user's own that's deleted stays with the characters that have it. | Tested (tests/api/characters.test.js) |
| No two styles that are offered share a name (ASCII case ignored), the catalogue's included. | Tested (tests/api/characters.test.js) |
| What's in a trash is what its `.trash` folder holds, a board's or the library's. What's deleted is there for 7 days and can be put back as it was. | Tested (`check`; tests/api/trash.test.js; tests/ui/trash.js). A file put there by someone else counts as deleted when it's first seen; in the library, only a folder that is a board. |
| After 7 days, on boards nobody uses too, or when the trash is emptied, it's erased: its file, its stills and the smaller copies of both, and nothing that something else uses. | Tested (`Week` in tests/props.rs; tests/api/trash.test.js). A newer video by the same name has its stills in the same folder: those stay. |
| What can't be moved to the trash stays on the board as it was. | Tested (tests/api/trash.test.js). Counterexample, fixed: it was off the board before its file was moved, and came back as a new item, without its place, caption or tags. |
| What's put back is what was deleted, never another file that has its name in the trash now. | Tested (tests/api/trash.test.js). Counterexample, fixed: the record of a file someone had taken out of the folder stayed, and stood for the next one by that name. |
| A file sent in parts is on the board once and whole, whatever part or answer is lost on the way; until then nothing of it is. | Tested (tests/api/uploads.test.js; tests/ui/uploads.js, through a proxy that refuses large requests and hangs up). |

## Timelines (`check` in tests/timelines.rs, after each of up to 23 random batches of edits; also tests/renders.rs and tests/agent_timeline.rs)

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
| Going back to a revision (`revert_to`) makes the timeline what it was then, as a new revision. | Tested (tests/api/timelines.test.js; tests/agent_timeline.rs). Only revisions made through the app since it started are kept (about the last 50 of the last 16 timelines changed); others are refused, saying which are kept. |
| Every refused edit says which it was (`edit 2 (move_clips)`), why, and what would work instead: the ids, names or places there are, how far it could go, the free time, the gaps. | Measured (tests/agent_timeline.rs): every one of its deliberately wrong edits. |
| A timeline written back whole (`PUT`) is the same timeline, and every timeline can be rendered. | Tested |
| Frame n of a render is the moment n/fps. A video shows its last frame at or before that moment. | Measured (tests/renders.rs), none wrong: every exported frame, the frame API's stills at the cuts, and the preview's stream from the start and from the middle. In the browser, each frame shown is the server's for its moment (tests/ui/timeline-play.js). |
| A sound starts with the picture it belongs to. | Measured (tests/renders.rs): a flash and its beep land in the same frame, where they were put. |
| A frame is put together the same way wherever it's shown: the export, the preview's stream and the frame API share one path (in YUV, BT.709). | Measured (tests/renders.rs): export and frame API agree to at least 35 dB, in numbered frames and in colour. |
| Playing the preview costs the server a bounded share of its CPU and memory, and the stream stays ahead of playback. | Measured (benches/preview/mod.rs: `cargo bench --bench preview`): at most 1.3 CPU seconds for each second played, 80 MB held by the server while streaming, and no ffmpeg left running after 30 streams started and dropped. |
| Played in the browser, the preview's sound is where it is on the timeline, and stays so. | Measured. Each beep of the server's stream, asked for from anywhere, is at its moment to within 0.5 ms and whole from its first sample (tests/api/timeline-sync.test.js); in the browser, through cuts, a mute and a jump, each beep is heard within 2 ms of the video's clock and seen with its flash within 45 ms, without drift (tests/ui/timeline-sync.js). Counterexamples, fixed: sound read from part way into a file came in faint for its first 5 to 10 ms, as compressed sound needs the piece before; a stream made again part way began off the grid of AAC frames (1024 samples), so a part of one frame lay over another, and the sound was out by 5 to 19 ms till the next jump. |
| A change made while the preview plays (by you or the assistant) stops the playhead till it's come, then it goes on: nothing from before the change is seen or heard after it, and the playhead never goes back. | Measured (tests/ui/timeline-live.js): it stops within 0.1 s, only the part changed is made again, and it goes on once 0.25 s of that has come. Counterexamples, fixed: what the browser had already read ahead played on after the change, till it was made to seek to where it stopped; going on from its clock went back one frame, as it may have shown a frame past it; and so did going on from exactly where that frame starts, in 3 of 10 changes, as browsers may then show the one before. Every seek now goes 1 ms inside its frame (a step with the arrows had the same fault, rarely). |
| The preview's picture is made as large as it's shown (the board's zoom included), as far as the connection keeps up; or, chosen Full, as exported. The bar says which, at what size and why. | Tested (tests/ui/timeline-play.js, tests/ui/timeline-net.js, tests/api/timeline-live.test.js). Counterexamples, fixed: a zoom while it played wasn't seen for up to 20 s; the view made smaller capped what the connection was thought to carry. |
| Made smaller, nothing that's come is thrown away. | Tested (tests/ui/timeline-play.js): the smaller pictures are asked for from where what's there runs out. Counterexample, fixed: 20 s already there at 640 px were asked for again at 320. |
| A title is shown whatever its board is called. | Tested (tests/api/timelines.test.js). Counterexample, fixed: in a board called `Bob's board`, ffmpeg couldn't find a title's words, and videos came without them. |
| A title's words are shown as they're written. | Tested (tests/api/timelines.test.js, `100% "done"`). Counterexample, fixed: ffmpeg took a `%` for the start of a code of its own, and newer ones refused the title. |
| The mix never goes past full scale: where it would, it's turned down, not cut off; and the levels check says so. | Tested (tests/api/timeline-mix.test.js): two loud tracks together peak between 0.85 and 1 with no flat tops. The export, the preview and the levels are mixed by one mixer (src/server/media/render/audio.rs). |
| Moving the playhead while stopped or paused shows a frame at once once it's been moved about in: no veil. | Tested (tests/ui/timeline-play.js): paused within what the stream has, the video's own frame; stopped, a kept frame within a second of the playhead till its own comes. Frames are kept by what's in them, so an edit loses only the ones it changes. |
| A video on the board that can't go on says so within a second, and then why: a slow connection, no data, no connection (it goes on by itself where it was), or a file that's gone or can't be played. | Tested (tests/ui/video-loading.js), through a link that's slowed, silenced and cut. |

## What assistants do and are told (tests/edits.rs, on random lists of edits; tests/api/edits.test.js, tests/api/mcp.test.js, tests/api/answers.test.js)

| Rule | Status |
|---|---|
| Every item has a number. It's never given to another item, and it's the same after the item was deleted and put back. | Tested (also tests/api/assistants.test.js). Counterexamples, fixed: a board read again while others added to it was read from disk before their change and put in place after it, so numbers were given twice; a refused list named a number that the next item got. |
| A list of edits is made whole or not at all: when one is refused, the board and its folder are as they were. | Tested |
| `undo` puts back what the revision changed, exactly, and undoing that does it again. What was changed since by someone else stays, and the reply says so. | Tested. Counterexamples, fixed: an item moved and then deleted in one list came back where it was moved to; a text changed through one of its places, and shown on another page in the same list, stayed changed; a tag merged away couldn't come back when its name was taken again; pages came back in another order; a page went with the zone someone had drawn on it since. |
| A reply offers to take back only what the call itself changed. | Tested (tests/api/undo.test.js). Counterexample, fixed: an edit that changed nothing named the board's last revision, the user's, and taking that back lost what they had written. |
| What `arrange` and `add_text` lay out doesn't overlap, and unless `x` and `y` are given it's on nothing else either; nor do images asked for by several calls at once. | Tested. Counterexamples, fixed: four calls at once put their images on one spot (tests/api/assistants.test.js); a zone counted as full once its left edge was (tests/api/places.test.js). |
| Every place is a number a board can be drawn at: at most 1e9 px from the middle, and a gap is 0 or more. | Tested (tests/api/places.test.js). Counterexamples, fixed: a negative gap, or a text at 1e18 px, hung the server; one moved by 1.5e308 px left a board that couldn't be opened. |
| Nothing leaves its page unless the edit says a page, a zone or an item elsewhere. | Tested (`regression_moved_to_a_spot_stays_on_its_page`). Counterexample, fixed: `move` with only `x` and `y` took items to the first page. |
| Deleting by what items are, not by number, needs how many that is. | Tested (tests/api/edits.test.js) |
| An assistant is told once of what others changed since its last call, and never of its own changes. | Tested (tests/api/mcp.test.js, tests/api/changes.test.js) |
| An assistant doesn't write over a text that others changed until it's been shown the whole of it as it is now. One that began before the app was started may have missed a change to any text. | Tested (tests/api/assistants.test.js). Counterexamples, fixed: news that only counted the texts was taken for having read them; a text rewritten in the board's folder was no news at all. |
| What's asked for is done on the board that's said, and nowhere else, whatever anyone has open; what goes on after the call lands there too. Without a board, or with an id there's none by, nothing is done and the reply says which there are; with a name, it says the id. | Tested (tests/api/assistants.test.js, tests/api/boards.test.js, tests/api/mcp.test.js). Counterexamples, fixed: when there was one open board for everyone, files that were downloading landed on the one opened meanwhile; a generation asked for over the REST API had forgotten its board. |
| A board's id never changes and never means another board: not when it's renamed, moved by another program, deleted and restored, or copied (the copy gets its own), nor when the app is started again or crashes. | Tested (tests/api/boards.test.js, tests/api/assistants.test.js). Counterexamples, fixed: when boards were said by name, an assistant's old numbers and revisions worked on another board that had got the name; a copy made by hand just before its board was deleted took over the id. |
| An assistant can ask what the user has in front of them, in every tab; nothing it does changes that. | Tested (tests/api/screens.test.js, tests/ui/boards.js) |
| A call of an assistant is answered within a minute, whatever is slow: what isn't there by then goes on and lands by itself, also if the caller hangs up. | Tested (tests/api/assistants.test.js). Counterexamples, fixed: one slow link lost all the files of its call; 12 images from the same 4 photos took 20 s to ask for, as each prepared all of them again. |
| Every tool refuses an argument it doesn't know. | Tested, for each (tests/api/answers.test.js) |
| No answer is longer than about 14,000 characters (40,000 for whole texts), and all the tools' descriptions together are at most 32,000, however large the board is. | Tested on 145 items and on 5,400 (tests/api/answers.test.js); on 82,000, `cargo bench --bench answers -- X100` prints it. Counterexamples, fixed: 100 times the pages made `get_board` 64,000 characters long, and a page of 66,000 items came as 9.7 million; one title shown on 791 pages made a line of 60,000; what had changed since a revision came as 212,000. |
| Undoing takes about as long as doing, however much it was. | Measured on 82,000 items: 66,130 are deleted in 4.6 s and put back in 5.3 s. Counterexample, fixed: each one put back looked through the whole trash, 139 s in all, with every board closed to everyone. |

## What pages are sent

| Rule | Status |
|---|---|
| A page that only ever asks `?since=` has exactly what a page loading the whole board has, made anew from nothing. | Tested, after every kind of change (text edits on disk, keyframes and posters, generations landing, zones moved), plus a 400-item board on two pages. Counterexamples, fixed: an item that was not moved but whose other places changed was given the previous item's zone tags; a change to one place of a file didn't send its other places again (`regression_long_text_shown_then_moved_to_page`, `regression_zone_undo_page_then_show_on`). |
| What's generated lands where its placeholder is at that moment, in every open page, also while it's being dragged. | Tested (tests/ui/making.js, tests/api/generate.test.js) |
| No pattern keeps the board busy: it's given up after 2 s in all, or 100,000 steps in one text, and the reply says so. | Tested (tests/api/edits.test.js) |
| What's generated covers nothing that its placeholder left free: if it comes out taller, it's made narrower, and the reply says so. | Tested (tests/edits.rs, tests/api/generate.test.js). Counterexample, fixed: it kept its width and covered what was below it. |
| A picture is shown by its file's name and version. | Tested (tests/ui/same-name.js). Counterexample, fixed: a new picture with a deleted one's file name was drawn as the deleted one. |
| The page and the server agree on which items each zone holds. | Tested against the page's own code from src/web/. Counterexample (a50a803, fixed earlier): a text ending in a line break was measured one line taller by the server. |
| What a board's list says of an item is what asking for that item alone says. | Tested |
| The page names all its files at once and browsers keep them until the app is updated, so on a slow link their number and how deeply they import each other cost next to nothing. | Tested (tests/api/ui.test.js). Counterexample, fixed: split into twice as many files, the page took 1.6 s to load instead of 1.1 s with 150 ms round trips. |
| A change from elsewhere never interrupts what someone's doing in the page: the search stays open with its words, a name being typed isn't saved or lost. | Tested (tests/ui/search.js, tests/ui/board-pages.js). Counterexamples, fixed: any change on the board closed and emptied the search; a page being named was made with the half typed so far. |
| A text changed by another program reaches open pages within a second (the folder is watched; one that can't be is looked through every second while a page is open, a watched one every 30 s too). | Tested. Counterexample, fixed: such a change never bumped the revision, so pages were not told. |

| A page shows the board in its address, and each tab its own: nothing done elsewhere switches it. Renamed, its address stays, and the page goes on with it; deleted, it says so and shows the list of boards. Whoever goes to one board and then another ends up on the latter. | Tested (tests/ui/boards.js), but for the last. Counterexample, fixed: an answer cut off half way was taken for an empty one, and the page stopped following changes. |
| At most 16 boards, or 200,000 items (about 600 MB), are in memory. One that leaves it loses nothing: not its numbers, nor what can be undone. | Tested, with 24 boards edited at once (tests/api/boards.test.js) |

## Signing in, when it's on (tests/api/auth.test.js, tests/ui/account.js)

| Rule | Status |
|---|---|
| Nothing of the app is answered to who isn't signed in, wherever the request comes from: no address the API describes, no file, nothing of the MCP server. | Tested, on every address in the API's description and those that aren't in it. |
| When who may sign in can't be read, the app doesn't start. | Tested |
| What's sent to who is signed in is never marked as something a proxy may keep and give to others. | Tested |
| Another site's page can't change anything, sign anyone in, or allow an assistant. | Tested |
| From one address, a passcode can be tried 10 times in 15 minutes, however many at once; that keeps nobody else out. | Tested |
| An assistant's token works for the MCP server only. Its code works once, for who asked and where it said; a refresh token used again ends all that came of it, but for a minute, as an answer can get lost. | Tested |
| A new passcode signs everyone out. | Tested |

## Pieces

| Rule | Status |
|---|---|
| A requested byte range is inside the file, first byte ≤ last, at most 4 MiB, and can't overflow. | Proved. Counterexample, fixed: Kani found `from + 4 MiB` overflowing for `from = 18446744073707454429`. |
| Reading MP4 boxes from any bytes never panics, and each box's contents lie inside what was read. | Proved (up to 24 bytes) |
| Recognising a video from its first bytes never panics, and only answers `mp4`/`mov` after `ftyp`. | Proved |
| Finding a web page's preview picture never panics, and finds the picture whatever surrounds it. | Tested. Counterexample, fixed: an `İ` before the tag made the found positions wrong, because lowercasing changes its length. |
| A file name made from anything is non-empty, at most 50 characters, has no path or leading dot, isn't one Windows keeps for a device (`con`, `nul`), and is the same when made again. | Tested |
| A text's height ignores one trailing line break, and is positive and finite. | Tested |
| Ctrl+C stops the app within 2 s whatever ffmpeg is doing, and no ffmpeg or half-made file outlives it. | Tested (tests/api/stop.test.js), with a long export running. Counterexample, fixed: it waited until ffmpeg was done, and a stopped export still had all its sound encoded, to be thrown away. |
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
