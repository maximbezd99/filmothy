use moodboard::media::ffmpeg::{Ffmpeg, Running, read_most};
use std::{process::Command, sync::mpsc, time::Duration};

fn ffmpeg(args: &[&str]) -> Command {
    let mut c = Ffmpeg::find().expect("ffmpeg").command();
    c.args(args);
    c
}

/// Found: a damaged video made ffmpeg say more than the pipe held. Nobody was reading it, so
/// ffmpeg stopped there, and its render stayed at 0% for good.
#[test]
fn an_ffmpeg_that_says_a_lot_still_finishes() {
    let (done, finished) = mpsc::channel();
    std::thread::spawn(move || {
        let noisy = ["-loglevel", "info", "-f", "lavfi", "-i", "testsrc=s=16x16:r=30:d=60", "-vf", "showinfo", "-f", "rawvideo", "-pix_fmt", "gray", "pipe:1"];
        let mut run = Running::with_output(ffmpeg(&noisy)).unwrap();
        let mut frames = vec![0; 16 * 16 * 30 * 60 + 1];
        let got = read_most(run.out.as_mut().unwrap(), &mut frames);
        done.send((got, run.finish())).unwrap();
    });
    let (got, ended) = finished.recv_timeout(Duration::from_secs(20)).expect("it stopped part way");
    assert_eq!((got, ended), (16 * 16 * 30 * 60, Ok(())));
}

#[test]
fn a_failure_says_what_ffmpeg_said_last() {
    let run = Running::without_output(ffmpeg(&["-i", "/nowhere/at-all.mp4", "-f", "null", "-"])).unwrap();
    let why = run.finish().unwrap_err();
    assert!(why.contains("at-all.mp4") && why.contains("No such file"), "{why}");
}
