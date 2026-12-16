//! Lists the microphones and the apps that can be listened to.
fn main() {
    println!("{:#?}\n{:#?}", transcriber_audio::mic::list().len(), transcriber_audio::apps::list());
    // only asks macOS: the microphone isn't opened
    println!("in a call: {:?}", transcriber_audio::call::under_way(&transcriber_audio::call::Caller::Any));
}
