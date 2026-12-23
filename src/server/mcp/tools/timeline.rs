use super::{Does, Tool};
use crate::mcp::args::*;
use crate::takes;

pub const TOOLS: &[Tool] = &[
    Tool {
        name: "create_timeline",
        title: "Create timeline",
        description: concat!(
            "Make a timeline on the board: a video edit made of other items on the board (videos, images, texts as titles, sounds), which the ",
            "user sees as a preview with tracks. It starts with a video track V1 and an audio track A1. Give `ops` (as in edit_timeline) to put ",
            "clips on it at once, e.g. [{\"op\":\"add_clip\",\"item\":412,\"duration\":4}, …, {\"op\":\"add_clip\",\"item\":97,",
            "\"track\":\"A1\",\"duration\":30}]: clips added without start follow one another on their track.",
        ),
        does: Does::Edits,
        takes: takes::of::<CreateTimeline>,
    },
    Tool {
        name: "get_timeline",
        title: "Get timeline",
        description: concat!(
            "A timeline in words: its revision, its tracks, top first, each with its clips in order (their place V1#1…, id, the item they show ",
            "and when, and the gaps between them), and warnings (black stretches, muted tracks, videos with bars, missing items; each says how ",
            "to fix it). With since (a revision): also what changed since then (clips moved, trimmed, added, removed; also the user's edits in ",
            "the page) and what each edit did. Without timeline: the board's timelines.",
        ),
        does: Does::Reads,
        takes: takes::of::<TimelineId>,
    },
    Tool {
        name: "edit_timeline",
        title: "Edit timeline",
        description: concat!(
            "Edit a timeline: clips, tracks, size, frame rate; undo. Takes a list of edits, all or none: one that can't be made says why and ",
            "what would work. Video tracks show pictures (videos, images, texts as titles over what's below) and play videos' sound; audio ",
            "tracks play sounds (or a video's sound). Tracks are listed top first: a higher video track covers the ones below. Clips on one ",
            "track never overlap. Most edits need no reading first; the reply says what each did, what changed and the timeline after.",
        ),
        does: Does::Edits,
        takes: takes::of::<EditTimeline>,
    },
    Tool {
        name: "view_timeline",
        title: "View timeline",
        description: concat!(
            "Look at a timeline as it will render: one frame (t), or a sheet of frames (times, or count frames spread from from to to; default ",
            "8 over all of it), labelled with their times.",
        ),
        does: Does::Reads,
        takes: takes::of::<ViewTimeline>,
    },
    Tool {
        name: "timeline_levels",
        title: "Timeline loudness",
        description: concat!(
            "How loud a timeline's mix is along the way (RMS and peak in dB below full scale; -90 is silence, 0 clips), as it will sound when ",
            "rendered, with warnings for silence and clipping. Use it to check music and voices are there and balanced.",
        ),
        does: Does::Reads,
        takes: takes::of::<TimelineLevels>,
    },
    Tool {
        name: "render_timeline",
        title: "Render timeline",
        description: concat!(
            "Render a timeline (or from–to of it) to an MP4 video. The whole timeline's video is put on the board beside it; a part is only ",
            "kept as a file (url), to check. Waits up to `wait` seconds (default 45), and says how far it is or what came of it. If it's ",
            "still running, follow it with check_render.",
        ),
        does: Does::Edits,
        takes: takes::of::<RenderTimeline>,
    },
    Tool {
        name: "check_render",
        title: "Check render",
        description: "How far a render is (optionally waiting for it to finish), or stop it.",
        does: Does::Edits,
        takes: takes::of::<CheckRender>,
    },
];
