use super::audio::RATE;
use std::process::Command;

/// Said of what comes in and of what goes out, so that ffmpeg converts nothing on the way.
const BT709: [&str; 8] = ["-color_range", "tv", "-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709"];

pub fn frames_in(c: &mut Command, (w, h): (u32, u32), fps: u32) {
    c.args(["-f", "rawvideo", "-pix_fmt", "yuv420p"]).args(BT709);
    c.args(["-s", &format!("{w}x{h}"), "-framerate", &fps.to_string(), "-i", "pipe:0"]);
}

pub fn sound_in(c: &mut Command) {
    c.args(["-f", "f32le", "-ar", &RATE.to_string(), "-ac", "2", "-i", "pipe:0"]);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Encoding {
    preset: &'static str,
    crf: &'static str,
    audio_bitrate: &'static str,
}

impl Encoding {
    pub const SHARP: Encoding = Encoding { preset: "veryfast", crf: "18", audio_bitrate: "192k" };
    pub const QUICK: Encoding = Encoding { preset: "superfast", crf: "21", audio_bitrate: "160k" };

    pub fn video(self, c: &mut Command) {
        c.args(["-c:v", "libx264", "-preset", self.preset, "-crf", self.crf, "-pix_fmt", "yuv420p"]).args(BT709);
    }

    pub fn audio(self, c: &mut Command) {
        c.args(["-c:a", "aac", "-b:a", self.audio_bitrate, "-ar", &RATE.to_string()]);
    }
}
