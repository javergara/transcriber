//! call <model id> <their sound> <the user's microphone> [alone]: transcribes the two ends of a call, as the app does.
//! `alone` doesn't tell voices apart.
use std::sync::{Arc, mpsc::channel};
use std::time::{Duration, Instant};
use transcriber_core::export;
use transcriber_engine::recogniser::{Device, Options, Recogniser, VoicePrinter};
use transcriber_engine::session::{Models, Names, Shared, listen, write_wav};

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let read = |i: usize| transcriber_audio::media::decode(args[i].as_ref(), |_, _| true);
    let (others, user) = (read(2)?, read(3)?);
    let models = Models {
        recogniser: Arc::new(Recogniser::load(&args[1], Device::Gpu)?),
        voice: if args.get(4).is_some() { None } else { Some(Arc::new(VoicePrinter::load()?)) },
        options: Options { language: None, clean: false },
    };
    let (theirs, from) = channel();
    let (mine, heard) = channel();
    // each comes on its own, as from two devices
    let play = |sound: Vec<f32>, to: std::sync::mpsc::Sender<Vec<f32>>, size: usize| {
        std::thread::spawn(move || {
            let start = Instant::now();
            for (i, c) in sound.chunks(size).enumerate() {
                let due = Duration::from_secs_f64((i * size) as f64 / 16_000.0);
                std::thread::sleep(due.saturating_sub(start.elapsed()));
                let _ = to.send(c.to_vec());
            }
        });
    };
    play(others, theirs, 1600);
    play(user, mine, 341);
    let ends = transcriber_audio::call::join_files(from, heard);
    let names = Names { user: "YO".into(), others: "LOS DEMÁS".into() };
    let shared = Shared::default();
    listen(models, ends, None::<()>, &names, &shared);
    let t = shared.read();
    let name = |i: usize| t.speakers.get(i).and_then(|s| s.name.clone()).unwrap_or(format!("Speaker {i}"));
    println!("{}", export::text(&t.segments, |i| t.speakers.person(i), name));
    if let Some(e) = &t.error {
        println!("error: {e}");
    }
    let to = std::env::temp_dir().join("call.wav");
    println!("{}", to.display());
    write_wav(&to, &t.audio)
}
