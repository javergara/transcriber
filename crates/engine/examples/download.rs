//! download <model id | Hugging Face address | file.gguf>: gets a model as the app would, and times it on the GPU.
use transcriber_engine::models::{look_up, store};
use transcriber_engine::recogniser::{Device, Recognise, Recogniser};

fn main() -> anyhow::Result<()> {
    let wanted = std::env::args().nth(1).expect("a model");
    let quiet = &mut |_, _| true;
    let model = match store().find(&wanted) {
        Some(m) => {
            if !store().is_stored(&m) {
                store().download(&m, quiet)?;
            }
            m
        }
        None if std::path::Path::new(&wanted).is_file() => store().import(wanted.as_ref(), quiet)?,
        None => {
            let files = look_up(&wanted)?;
            files.iter().for_each(|f| println!("  {} · {} MB", f.name(), f.bytes / 1_000_000));
            store().add_from_hub(&files[0], quiet)?
        }
    };
    println!(
        "{} · {} languages · {:?} · detects {} · clean {}",
        model.id,
        model.languages.len(),
        model.times,
        model.detects,
        model.clean
    );
    if model.times != transcriber_engine::models::Times::None || !model.languages.is_empty() {
        let clip = transcriber_audio::media::decode("crates/app/assets/bench.wav".as_ref(), |_, _| true)?;
        let b = Recogniser::load(&model.id, Device::Gpu)?.benchmark(&clip)?;
        println!("{:.2} s, {:.0}x", b.total, b.clip / b.total);
    }
    Ok(())
}
