use super::{Hints, Tool};
use crate::mcp::{args::{CreateCharacter, Id, SaveStyle, SearchAssets, UpdateCharacter}, schema};

pub const TOOLS: &[Tool] = &[
    Tool {
        name: "search_assets",
        title: "Search assets",
        description: concat!(
            "The catalogue characters are made from: about 650 features (body, face, hair, clothes, accessories…). Without query or category: ",
            "the styles (the user's own too), the sheet formats, and every category with how many features it has. ",
            "With a category and/or a query (words): the features, with the ids create_character and ",
            "update_character take. thumbnails: also see them (the first 12).",
        ),
        hints: Hints { read_only: true, destructive: false, idempotent: true, open_world: false },
        takes: schema::of::<SearchAssets>,
    },
    Tool {
        name: "create_character",
        title: "Create character",
        description: concat!(
            "Put a character on the board: a card of chosen features the user can go on editing. style: how it's drawn. format: what the ",
            "sheet shows. traits: a feature for each category, e.g. ",
            "{\"hairstyle\":\"hairstyle-bob\",\"top\":{\"item\":\"top-shirt\",\"color\":\"navy\"}} (see search_assets); ",
            "basics not given get a default. note: what the features don't say. random: choose the rest at random. Returns its id, features, and ",
            "the prompt to generate it with. Nothing is generated.",
        ),
        hints: Hints { read_only: false, destructive: false, idempotent: false, open_world: false },
        takes: schema::of::<CreateCharacter>,
    },
    Tool {
        name: "update_character",
        title: "Update character",
        description: concat!(
            "Change a character's style, format, note or features: only the categories given change (null takes one off). A feature that can't be worn with ",
            "others takes those off, said in `did`. Returns the character and its new prompt.",
        ),
        hints: Hints { read_only: false, destructive: false, idempotent: false, open_world: false },
        takes: schema::of::<UpdateCharacter>,
    },
    Tool {
        name: "get_character",
        title: "Get character",
        description: concat!(
            "A character: its style, format and features, the finished prompt (a reference sheet) with the aspect_ratio to generate it in, and ",
            "pictures of its features (references: urls on this server). Generate it with generate_image, or with anything else.",
        ),
        hints: Hints { read_only: true, destructive: false, idempotent: true, open_world: false },
        takes: schema::of::<Id>,
    },
    Tool {
        name: "save_style",
        title: "Save style",
        description: concat!(
            "Make a style of the user's own for characters, described in words, or change one (for every character that has it). It's kept with ",
            "the board and offered for each character. Give it to one with update_character.",
        ),
        hints: Hints { read_only: false, destructive: false, idempotent: false, open_world: false },
        takes: schema::of::<SaveStyle>,
    },
];
