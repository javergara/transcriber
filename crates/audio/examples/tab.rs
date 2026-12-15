//! tab <code> <file> <seconds>: sends a file to the app as the Chrome extension sends a tab.
use std::time::Duration;
use tungstenite::{Message, client::IntoClientRequest};

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let audio = transcriber_audio::media::decode(args[2].as_ref(), |_, _| true)?;
    let mut request = format!("ws://127.0.0.1:{}", transcriber_audio::tab::PORT).into_client_request()?;
    request.headers_mut().insert("origin", transcriber_audio::tab::ORIGIN.parse()?);
    let (mut ws, _) = tungstenite::connect(request)?;
    ws.send(Message::text(format!(r#"{{"code":"{}","title":"Radio de prueba","rate":16000}}"#, args[1])))?;
    println!("answer: {}", ws.read()?);
    for piece in audio.chunks(1600).take(args[3].parse::<usize>()? * 10) {
        ws.send(Message::binary(piece.iter().flat_map(|s| s.to_le_bytes()).collect::<Vec<u8>>()))?;
        std::thread::sleep(Duration::from_millis(100));
    }
    ws.close(None)?;
    while ws.read().is_ok() {}
    Ok(())
}
