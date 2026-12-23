use super::{Does, Tool};
use crate::mcp::args::*;
use crate::takes;

pub const TOOLS: &[Tool] = &[
    Tool {
        name: "generate_image",
        title: "Generate images",
        description: concat!(
            "Generate one or more images from prompts and put them on the board, side by side; or a character's sheet. Waits up to 50 seconds and returns ",
            "them to look at; what isn't done by then goes on by itself (check_generation). Billed to the user's OpenRouter account for each image: ",
            "only what they asked for.",
        ),
        does: Does::Spends,
        takes: takes::of::<GenerateImage>,
    },
    Tool {
        name: "generate_video",
        title: "Generate video",
        description: concat!(
            "Start generating a video from a prompt, optionally from images on the board. It takes a few minutes and lands on the board by itself ",
            "(check_generation waits for it). Billed to the user's OpenRouter account, often $0.50 or more each, and can't be cancelled: only what they ",
            "asked for. list_models says what each model takes and costs.",
        ),
        does: Does::Spends,
        takes: takes::of::<GenerateVideo>,
    },
    Tool {
        name: "check_generation",
        title: "Check generation",
        description: "Wait for what's being generated, and see how it went: the images themselves, or why it failed.",
        does: Does::Reads,
        takes: takes::of::<CheckGeneration>,
    },
    Tool {
        name: "list_generations",
        title: "List generations",
        description: "What was generated on this board, newest first: model, cost, prompt, the item it became or why it failed; and what it all cost.",
        does: Does::Reads,
        takes: takes::of::<ListGenerations>,
    },
    Tool {
        name: "list_models",
        title: "List models",
        description: concat!(
            "The models that generate images or videos: price, aspect ratios, how many reference images each takes; for videos also lengths, ",
            "resolutions, sound, and whether it takes a first and last frame.",
        ),
        does: Does::Fetches,
        takes: takes::of::<ListModels>,
    },
];
