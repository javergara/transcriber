//! folder <path|usual> [bring]: changes the models' folder, as the settings do.
use transcriber_engine::models::store;

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let to = (args[1] != "usual").then(|| args[1].clone().into());
    let mut last = 0;
    let bring = args.get(2).is_some();
    let result = store().change_folder(to, bring, &mut |done, _| {
        last = done;
        true
    });
    println!("{result:?}; copied {last} bytes; now {}", store().folder().display());
    store().speech().iter().filter(|m| store().is_stored(m)).for_each(|m| println!("  {} {}", m.id, m.bytes));
    Ok(())
}
