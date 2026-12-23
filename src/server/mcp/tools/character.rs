use super::{Does, Tool};
use crate::mcp::args::{CreateCharacter, GetCharacter, SaveStyle, SearchAssets, UpdateCharacter};
use crate::takes;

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
        does: Does::Reads,
        takes: takes::of::<SearchAssets>,
    },
    Tool {
        name: "create_character",
        title: "Create character",
        description: concat!(
            "Put a character on the board: a card of chosen features the user can go on editing. Nothing is generated: generate_image with its ",
            "number as `character` makes its sheet.",
        ),
        does: Does::Edits,
        takes: takes::of::<CreateCharacter>,
    },
    Tool {
        name: "update_character",
        title: "Update character",
        description: concat!(
            "Change a character's style, format, note or features: only the categories given change (null takes one off). A feature that can't be worn with ",
            "others takes those off, and the reply says so.",
        ),
        does: Does::Edits,
        takes: takes::of::<UpdateCharacter>,
    },
    Tool {
        name: "get_character",
        title: "Get character",
        description: "A character: its style, format and features; and its prompt, if asked for. (generate_image takes a character by its number.)",
        does: Does::Reads,
        takes: takes::of::<GetCharacter>,
    },
    Tool {
        name: "save_style",
        title: "Save style",
        description: concat!(
            "Make a style of the user's own for characters, described in words, or change one (for every character that has it). It's kept with ",
            "the board and offered for each character. Give it to one with update_character.",
        ),
        does: Does::Edits,
        takes: takes::of::<SaveStyle>,
    },
];
