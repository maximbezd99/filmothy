use super::{args::*, schema};
use serde_json::{Value, json};

pub struct Hints {
    read_only: bool,
    destructive: bool,
    idempotent: bool,
    /// Reaches beyond the board: the web, OpenRouter.
    open_world: bool,
}

impl Hints {
    fn json(&self) -> Value {
        let mut o = json!({ "openWorldHint": self.open_world });
        if self.read_only { o["readOnlyHint"] = json!(true); }
        if self.destructive { o["destructiveHint"] = json!(true); }
        if self.idempotent { o["idempotentHint"] = json!(true); }
        o
    }
}

pub struct Tool {
    pub name: &'static str,
    title: &'static str,
    description: &'static str,
    hints: Hints,
    takes: fn() -> Value,
}

impl Tool {
    pub fn json(&self) -> Value {
        json!({ "name": self.name, "title": self.title, "description": self.description, "inputSchema": (self.takes)(), "annotations": self.hints.json() })
    }
}

pub const TOOLS: &[Tool] = &[
    Tool {
        name: "list_boards",
        title: "List boards",
        description: "List the user's boards (name, item count, whether it's the open one), most recently opened first.",
        hints: Hints { read_only: true, destructive: false, idempotent: false, open_world: false },
        takes: schema::of::<Nothing>,
    },
    Tool {
        name: "open_board",
        title: "Open board",
        description: "Open a board by name (see list_boards). The user's browser switches to it.",
        hints: Hints { read_only: false, destructive: false, idempotent: false, open_world: false },
        takes: schema::of::<OpenBoard>,
    },
    Tool {
        name: "create_board",
        title: "Create board",
        description: "Create a new, empty board and open it.",
        hints: Hints { read_only: false, destructive: false, idempotent: false, open_world: false },
        takes: schema::of::<Name>,
    },
    Tool {
        name: "rename_board",
        title: "Rename board",
        description: "Rename a board.",
        hints: Hints { read_only: false, destructive: false, idempotent: true, open_world: false },
        takes: schema::of::<RenameBoard>,
    },
    Tool {
        name: "delete_board",
        title: "Delete board",
        description: concat!(
            "Delete a whole board with everything on it (its folder is moved to the library's .trash folder, not erased). Only when the user ",
            "asks for it.",
        ),
        hints: Hints { read_only: false, destructive: true, idempotent: false, open_world: false },
        takes: schema::of::<DeleteBoard>,
    },
    Tool {
        name: "get_board",
        title: "Get board",
        description: concat!(
            "Overview of the open board: its name, its pages (with how many images, videos, texts, sounds and timelines each holds) and its ",
            "tags. Tags say if they're marked `skip` (left out unless asked for), pages which zones they have. Use get_page to read a page's ",
            "items.",
        ),
        hints: Hints { read_only: true, destructive: false, idempotent: false, open_world: false },
        takes: schema::of::<Nothing>,
    },
    Tool {
        name: "get_page",
        title: "Get page",
        description: concat!(
            "The items on one page: id, kind (image/video/text/audio/timeline), position, size, stacking order, text, caption, priority and tags. Texts ",
            "longer than 200 characters are cut short (`text_truncated`); generated items are marked `generated`. Fields at their default ",
            "(priority, font size) are left out. Use get_item for everything about one item. For a large page that has zones, the answer is an ",
            "overview of them instead, unless you pass `tag`, `untagged` or `all`. Items with a tag marked `skip` are left out and counted in ",
            "`left_out`.",
        ),
        hints: Hints { read_only: true, destructive: false, idempotent: false, open_world: false },
        takes: schema::of::<GetPage>,
    },
    Tool {
        name: "get_item",
        title: "Get item",
        description: concat!(
            "Everything about one item: full text, caption, source link, file, pixel size, and for generated items the generation record ",
            "(prompt, model, cost, duration).",
        ),
        hints: Hints { read_only: true, destructive: false, idempotent: false, open_world: false },
        takes: schema::of::<Id>,
    },
    Tool {
        name: "view_images",
        title: "View images",
        description: concat!(
            "Look at images on the open board. Returns the pictures themselves, each labelled with its item id. A video asked for by id comes ",
            "as its keyframes (stills where its picture changes, with their times); otherwise as one still. Without ids, returns images in ",
            "reading order (top to bottom).",
        ),
        hints: Hints { read_only: true, destructive: false, idempotent: false, open_world: false },
        takes: schema::of::<ViewImages>,
    },
    Tool {
        name: "search",
        title: "Search the board",
        description: concat!(
            "Find items on the open board by what they show or say, described in words: an image by what's in it, a video by any moment in it ",
            "(with the time of the moment that matches), a text by what it's about. Works on descriptions, not only exact words (\"a rider ",
            "falling into wheat at sunset\"). Returns two lists, each best first: `pictures` (images and videos) and `texts`, with item ids, ",
            "their page and a score (pictures: about 0.2 unrelated to 0.5 very close; texts score higher, so don't compare the two). Look at ",
            "the top pictures with view_images to be sure: the first isn't always the right one.",
        ),
        hints: Hints { read_only: true, destructive: false, idempotent: false, open_world: false },
        takes: schema::of::<SearchBoard>,
    },
    Tool {
        name: "add_text",
        title: "Add text",
        description: "Add a text reference (a word, phrase or note) to the board. It's saved as a .md file in the board folder.",
        hints: Hints { read_only: false, destructive: false, idempotent: false, open_world: false },
        takes: schema::of::<AddText>,
    },
    Tool {
        name: "add_image_from_url",
        title: "Add image, video or sound from URL",
        description: concat!(
            "Download an image, a video file (MP4, MOV) or a sound (MP3, WAV, M4A, AAC, Ogg, Opus, FLAC) into the board. A link to a web page ",
            "uses that page's preview image.",
        ),
        hints: Hints { read_only: false, destructive: false, idempotent: false, open_world: true },
        takes: schema::of::<AddFromUrl>,
    },
    Tool {
        name: "generate_image",
        title: "Generate image",
        description: concat!(
            "Generate an image from a text prompt with an OpenRouter image model and add it to the board. Needs an OpenRouter API key, which ",
            "the user sets in the app (Generate button); this is billed to their OpenRouter account, so generate only what the user asked for. ",
            "Can take up to a few minutes.",
        ),
        hints: Hints { read_only: false, destructive: false, idempotent: false, open_world: true },
        takes: schema::of::<GenerateImage>,
    },
    Tool {
        name: "list_image_models",
        title: "List image models",
        description: concat!(
            "The models generate_image can use: id, name, price per image in USD (`from`: the lowest tier), aspect ratios, and how many ",
            "reference images each takes (`max_references`; left out: none) or needs.",
        ),
        hints: Hints { read_only: true, destructive: false, idempotent: false, open_world: true },
        takes: schema::of::<ListImageModels>,
    },
    Tool {
        name: "list_video_models",
        title: "List video models",
        description: concat!(
            "The models generate_video can use. They differ a lot: each lists the lengths (seconds), resolutions and aspect ratios it takes, ",
            "whether it has sound, whether it takes a first and last frame, how many reference images it takes (and the length or resolutions ",
            "it's limited to with them), and its price per second, in US dollars.",
        ),
        hints: Hints { read_only: true, destructive: false, idempotent: false, open_world: true },
        takes: schema::of::<Nothing>,
    },
    Tool {
        name: "generate_video",
        title: "Generate video",
        description: concat!(
            "Start generating a video from a prompt, optionally animating images from the board. Returns right away with a generation id; a ",
            "placeholder shows on the board, and the video replaces it when it's done, usually after a few minutes (check_generation waits for ",
            "it). Billed to the user's OpenRouter account, and much more expensive than images (often $0.50 or more each), so generate only ",
            "what the user asked for, and see list_video_models for prices and for what each model accepts. A started video can't be cancelled.",
        ),
        hints: Hints { read_only: false, destructive: false, idempotent: false, open_world: true },
        takes: schema::of::<GenerateVideo>,
    },
    Tool {
        name: "check_generation",
        title: "Check generation",
        description: "How a video generation is doing. If it's still running, waits up to 45 seconds for it to finish; call again if it's still `running`.",
        hints: Hints { read_only: true, destructive: false, idempotent: false, open_world: false },
        takes: schema::of::<CheckGeneration>,
    },
    Tool {
        name: "dismiss_generation",
        title: "Dismiss failed video",
        description: "Take a failed video's placeholder off the board. It stays in list_generations.",
        hints: Hints { read_only: false, destructive: false, idempotent: true, open_world: false },
        takes: schema::of::<Dismiss>,
    },
    Tool {
        name: "add_image_from_base64",
        title: "Add image, video or sound from data",
        description: concat!(
            "Add an image (PNG, JPEG, GIF, WebP, AVIF, BMP or SVG), a video (MP4, MOV) or a sound (MP3, WAV, M4A, AAC, Ogg, Opus, FLAC) from ",
            "base64 data. A data: URL is also accepted.",
        ),
        hints: Hints { read_only: false, destructive: false, idempotent: false, open_world: false },
        takes: schema::of::<AddFromBase64>,
    },
    Tool {
        name: "update_item",
        title: "Update item",
        description: "Move, resize or edit an item. Only the fields you pass change.",
        hints: Hints { read_only: false, destructive: false, idempotent: true, open_world: false },
        takes: schema::of::<UpdateItem>,
    },
    Tool {
        name: "show_on_page",
        title: "Show on another page",
        description: concat!(
            "Add a reference to an item on one more page, without copying it: the reference has its own id, place and size, while text, ",
            "caption, tags and priority stay shared. delete_item takes it off one page only. Only the original can be moved to another page ",
            "(its references keep working).",
        ),
        hints: Hints { read_only: false, destructive: false, idempotent: false, open_world: false },
        takes: schema::of::<ShowOnPage>,
    },
    Tool {
        name: "create_zone",
        title: "Create zone",
        description: concat!(
            "Mark a rectangle on a page as a zone: every item in it (by its middle) gets the zone's tag, for as long as it's there. Several ",
            "zones can have the same tag, and zones can overlap or lie inside each other.",
        ),
        hints: Hints { read_only: false, destructive: false, idempotent: false, open_world: false },
        takes: schema::of::<CreateZone>,
    },
    Tool {
        name: "update_zone",
        title: "Update zone",
        description: "Move or resize a zone, or give it another tag. Items stay where they are unless you pass move_items.",
        hints: Hints { read_only: false, destructive: false, idempotent: false, open_world: false },
        takes: schema::of::<UpdateZone>,
    },
    Tool {
        name: "delete_zone",
        title: "Delete zone",
        description: "Remove a zone. The items in it stay, without the zone's tag.",
        hints: Hints { read_only: false, destructive: true, idempotent: false, open_world: false },
        takes: schema::of::<Id>,
    },
    Tool {
        name: "update_tag",
        title: "Update tag",
        description: "Rename or recolour a tag, or mark it `skip`: items with it are then left out of what you read unless you ask for that tag.",
        hints: Hints { read_only: false, destructive: false, idempotent: true, open_world: false },
        takes: schema::of::<UpdateTag>,
    },
    Tool {
        name: "create_tag",
        title: "Create tag",
        description: "Create a tag on the open board (or get the existing one with that name). Assign tags with update_item.",
        hints: Hints { read_only: false, destructive: false, idempotent: false, open_world: false },
        takes: schema::of::<CreateTag>,
    },
    Tool {
        name: "create_page",
        title: "Create page",
        description: "Add a page to the open board.",
        hints: Hints { read_only: false, destructive: false, idempotent: false, open_world: false },
        takes: schema::of::<CreatePage>,
    },
    Tool {
        name: "rename_page",
        title: "Rename page",
        description: "Rename a page of the open board.",
        hints: Hints { read_only: false, destructive: false, idempotent: true, open_world: false },
        takes: schema::of::<RenamePage>,
    },
    Tool {
        name: "delete_page",
        title: "Delete page",
        description: "Delete a page and every item on it (files go to the board's .trash folder). A board always keeps at least one page.",
        hints: Hints { read_only: false, destructive: true, idempotent: false, open_world: false },
        takes: schema::of::<DeletePage>,
    },
    Tool {
        name: "list_generations",
        title: "List generations",
        description: concat!(
            "Images and videos generated on the open board, newest first: generation id, item id, status (ok, failed or running), model, ",
            "aspect ratio, cost in USD, seconds taken, prompt (cut to 120 characters) and errors; plus totals.",
        ),
        hints: Hints { read_only: true, destructive: false, idempotent: false, open_world: false },
        takes: schema::of::<ListGenerations>,
    },
    Tool {
        name: "create_timeline",
        title: "Create timeline",
        description: concat!(
            "Make a timeline on the board: a video edit made of other items on the board (videos, images, texts as titles, sounds), which the ",
            "user sees as a preview with tracks. It starts with a video track V1 and an audio track A1. Pass ops (as in edit_timeline) to put ",
            "clips on it at once, e.g. [{\"op\":\"add_clip\",\"item\":\"<id>\",\"duration\":4}, …, {\"op\":\"add_clip\",\"item\":\"<music ",
            "id>\",\"track\":\"A1\",\"duration\":30}]: clips added without start follow one another on their track. Returns its id, its ",
            "revision, a summary (each track's clips in order, with gaps) and warnings.",
        ),
        hints: Hints { read_only: false, destructive: false, idempotent: false, open_world: false },
        takes: schema::of::<CreateTimeline>,
    },
    Tool {
        name: "get_timeline",
        title: "Get timeline",
        description: concat!(
            "A timeline: a summary in words (tracks top first, each with its clips in order: their place #1…, id, what they show and when, and ",
            "the gaps between them), then the timeline as JSON (with rev, the revision), the gaps on video tracks and warnings (black ",
            "stretches, muted tracks, videos with bars, missing items; each says how to fix it). With since (a revision): also what changed ",
            "since then (clips moved, trimmed, added, removed; also the user's edits in the page) and what each edit did. Without id: the ",
            "board's timelines.",
        ),
        hints: Hints { read_only: true, destructive: false, idempotent: true, open_world: false },
        takes: schema::of::<TimelineId>,
    },
    Tool {
        name: "edit_timeline",
        title: "Edit timeline",
        description: concat!(
            "Edit a timeline: a list of edits made in order, all or none (an edit that can't be made says why, and nothing changes). Put board ",
            "items on tracks (add_clip), move, trim, cut or remove clips, add, rename, mute, hide, solo, lock, reorder or remove tracks, ",
            "change the size or frame rate. Video tracks show pictures (videos, images, texts as titles over what's below) and play videos' ",
            "sound; audio tracks play sounds (or a video's sound). Tracks are listed top first: a higher video track covers the ones below. ",
            "Clips on one track never overlap. Clips can be said by id, by place on their track (V1#2) or by a moment (V1@12.5), tracks by ",
            "name, id or place, so most edits need no reading first. Returns what each edit did, what changed (each clip moved, trimmed, added ",
            "or removed), the new revision, the summary (each track's clips in order) and warnings. An edit that's refused says which (edit 2 ",
            "(move_clips)), why, and what would work. dry_run: only see what they'd make. revert_to: undo, back to an earlier revision.",
        ),
        hints: Hints { read_only: false, destructive: false, idempotent: false, open_world: false },
        takes: schema::of::<EditTimeline>,
    },
    Tool {
        name: "view_timeline",
        title: "View timeline",
        description: concat!(
            "Look at a timeline as it will render: one frame (t), or a sheet of frames (times, or count frames spread from from to to; default ",
            "8 over all of it), labelled with their times.",
        ),
        hints: Hints { read_only: true, destructive: false, idempotent: true, open_world: false },
        takes: schema::of::<ViewTimeline>,
    },
    Tool {
        name: "timeline_levels",
        title: "Timeline loudness",
        description: concat!(
            "How loud a timeline's mix is along the way (RMS and peak in dB below full scale; -90 is silence, 0 clips), as it will sound when ",
            "rendered, with warnings for silence and clipping. Use it to check music and voices are there and balanced.",
        ),
        hints: Hints { read_only: true, destructive: false, idempotent: true, open_world: false },
        takes: schema::of::<TimelineLevels>,
    },
    Tool {
        name: "render_timeline",
        title: "Render timeline",
        description: concat!(
            "Render a timeline (or from–to of it) to an MP4 video. The whole timeline's video is put on the board beside it; a part is only ",
            "kept as a file (url), to check. Waits up to `wait` seconds (default 60) and returns the render: status (running, done, failed, ",
            "stopped), progress, the video's item and url, and warnings. If it's still running, follow it with check_render.",
        ),
        hints: Hints { read_only: false, destructive: false, idempotent: false, open_world: false },
        takes: schema::of::<RenderTimeline>,
    },
    Tool {
        name: "check_render",
        title: "Check render",
        description: "How far a render is (optionally waiting for it to finish), or stop it.",
        hints: Hints { read_only: false, destructive: false, idempotent: false, open_world: false },
        takes: schema::of::<CheckRender>,
    },
    Tool {
        name: "delete_item",
        title: "Delete item",
        description: concat!(
            "Remove an item from its page. Its file is moved to the board's .trash folder, not erased. If it's on other pages too (`also_on`), ",
            "it stays there.",
        ),
        hints: Hints { read_only: false, destructive: true, idempotent: false, open_world: false },
        takes: schema::of::<Id>,
    },
];
