//! Lists the microphones and the apps that can be listened to.
fn main() {
    println!("{:#?}\n{:#?}", transcriber_audio::mic::list().len(), transcriber_audio::apps::list());
}
