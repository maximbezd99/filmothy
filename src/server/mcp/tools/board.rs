use super::{Does, Tool};
use crate::mcp::args::*;
use crate::takes;

pub const TOOLS: &[Tool] = &[
    Tool {
        name: "get_board",
        title: "Get board",
        description: concat!(
            "A board from above: its pages with what's on each and their zones, tags, timelines, where on it the user is and what they have ",
            "selected right now, and the revision. Start here. Stays short on boards of any size.",
        ),
        does: Does::Reads,
        takes: takes::of::<GetBoard>,
    },
    Tool {
        name: "get_items",
        title: "Get items",
        description: concat!(
            "The items that match all the filters given, a line each, in reading order: number, kind, place, size, text or caption, tags. With just a ",
            "page that's too large to list, an outline of it: its zones and headings, to ask for one with `tag` or `under`. With `items` (numbers): ",
            "everything about each: the whole text, how it was generated, its file.",
        ),
        does: Does::Reads,
        takes: takes::of::<GetItems>,
    },
    Tool {
        name: "search",
        title: "Search the board",
        description: concat!(
            "Find items anywhere on the board. First those that have the words in their text, caption or prompt (a code, a name, a quote), then what's ",
            "like it by meaning: pictures by what they show, videos by any moment in them (with its time), texts by what they're about, such as ",
            "\"a rider falling into wheat at sunset\".",
        ),
        does: Does::Reads,
        takes: takes::of::<SearchBoard>,
    },
    Tool {
        name: "view_images",
        title: "View images",
        description: concat!(
            "Look at images and videos: one large, or many on one sheet, each with its number. Say them by number, or with the same filters as ",
            "get_items. A video by itself comes as its keyframes (stills where its picture changes), with their times.",
        ),
        does: Does::Reads,
        takes: takes::after::<ViewImages, GetItems>,
    },
    Tool {
        name: "view_page",
        title: "View page",
        description: concat!(
            "See how a page, or a part of it, is laid out: a drawing with everything in its place and numbered. To check a layout, or before ",
            "changing one.",
        ),
        does: Does::Reads,
        takes: takes::of::<ViewPage>,
    },
    Tool {
        name: "edit_board",
        title: "Edit board",
        description: concat!(
            "Change anything on the board: add and rewrite texts, tag, move, resize, arrange, show on other pages, delete and restore items; pages, tags ",
            "and zones; undo. Takes a list of edits, made in order as one revision, all or none: if one can't be made, nothing changes and the error ",
            "says which, why, and what would work. Says what each did, by number, and warns of things that now lie on each other.",
        ),
        does: Does::Edits,
        takes: takes::of::<EditBoard>,
    },
    Tool {
        name: "add_media",
        title: "Add images, videos or sounds",
        description: concat!(
            "Put images (PNG, JPEG, GIF, WebP, AVIF, BMP, SVG), videos (MP4, MOV) or sounds (MP3, WAV, M4A, AAC, Ogg, Opus, FLAC) on the board: from links, ",
            "files on the machine Filmothy runs on, or data: URLs. Several in one call are laid out together.",
        ),
        does: Does::Edits,
        takes: takes::of::<AddMedia>,
    },
    Tool {
        name: "list_boards",
        title: "List boards",
        description: "The user's boards, the last used first, and which are open in their browser.",
        does: Does::Reads,
        takes: takes::of::<Nothing>,
    },
    Tool {
        name: "get_user_screen",
        title: "What the user sees",
        description: concat!(
            "What the user has in front of them right now, in every browser tab with Filmothy: which board and page, what's selected (an item, a ",
            "zone, clips in a timeline and its playhead), what part of the page is in sight and what's there, what they're writing or searching for, ",
            "how long ago they last did something. For when they say \"this\", \"here\", \"these\", or don't say which board.",
        ),
        does: Does::Reads,
        takes: takes::of::<Nothing>,
    },
    Tool {
        name: "create_board",
        title: "Create board",
        description: "Make a new, empty board.",
        does: Does::Edits,
        takes: takes::of::<CreateBoard>,
    },
    Tool {
        name: "rename_board",
        title: "Rename board",
        description: "Rename a board. Its id stays the same.",
        does: Does::Edits,
        takes: takes::of::<RenameBoard>,
    },
    Tool {
        name: "delete_board",
        title: "Delete board",
        description: "Delete a whole board. It stays in the trash for 7 days, where the user can restore it. Only when the user asks for it.",
        does: Does::Deletes,
        takes: takes::of::<Nothing>,
    },
];
