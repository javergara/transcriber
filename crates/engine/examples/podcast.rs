//! podcast <name>: searches, lists episodes, and compares Apple's directory with the feed.
use transcriber_engine::podcasts;

fn main() -> anyhow::Result<()> {
    let found = podcasts::search(&std::env::args().nth(1).unwrap_or_default())?;
    for p in &found {
        println!("{} — {}", p.name, p.author);
    }
    let first = found.first().expect("something is found");
    for e in podcasts::episodes(first)?.iter().take(3) {
        println!("  directory: {} · {} · {:?}", e.title, e.date, e.seconds);
    }
    let (feed, episodes) = podcasts::from_address(&first.feed)?;
    println!(
        "  feed {} has {} episodes; newest {:?}",
        feed.name,
        episodes.len(),
        episodes.first().map(|e| (&e.title, e.seconds))
    );
    Ok(())
}
