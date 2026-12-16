//! transcribe <model id or .gguf> <file> [live|ahead] [gpu|cpu] [language]: what the app does, without the UI.
use std::sync::{Arc, mpsc::channel};
use std::time::Instant;
use transcriber_core::export;
use transcriber_engine::recogniser::{Device, Options, Recogniser, VoicePrinter};
use transcriber_engine::session::{Models, Names, Shared, listen, run_ahead};

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let arg = |i: usize| args.get(i).map(String::as_str);
    let device = if arg(4) == Some("cpu") { Device::Cpu } else { Device::Gpu };
    let audio = transcriber_audio::media::decode(args[2].as_ref(), |_, _| true)?;
    let seconds = audio.len() as f64 / 16000.0;
    let recogniser = match args[1].ends_with(".gguf") {
        true => Recogniser::open(args[1].as_ref(), device)?,
        false => Recogniser::load(&args[1], device)?,
    };
    println!("times: {:?}", recogniser.times);
    let models = Models {
        recogniser: Arc::new(recogniser),
        voice: Some(Arc::new(VoicePrinter::load()?)),
        options: Options { language: arg(5).map(Into::into), clean: false },
    };
    let shared = Shared::default();
    let t = Instant::now();
    if arg(3) == Some("live") {
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            for c in audio.chunks(1600) {
                let _ = tx.send((c.to_vec(), vec![]));
                std::thread::sleep(std::time::Duration::from_millis(50)); // twice real time
            }
        });
        let names = Names { user: "Me".into(), others: "Others".into() };
        listen(models, rx, None::<()>, &names, &shared);
    } else {
        shared.edit(|t| t.audio = audio);
        run_ahead(models, &shared);
    }
    let r = shared.read();
    println!("{seconds:.0} s in {:?}, model {:.2} s, error {:?}", t.elapsed(), r.busy, r.error);
    println!("language {:?}", r.segments.first().and_then(|s| s.language.as_deref()));
    let name = |i: usize| format!("Speaker {}", i + 1);
    println!("{}\n", export::text(&r.segments, |i| r.speakers.person(i), name));
    println!("{}", export::srt(&r.segments).lines().take(8).collect::<Vec<_>>().join("\n"));
    Ok(())
}
