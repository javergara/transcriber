//! Translates for real, if this Mac has the languages.
use transcriber_translate::{Status, status, translate};

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRunLoopRun();
}

fn check() {
    assert_eq!(status("en", "el"), Status::Unsupported);
    if status("en", "es") != Status::Installed {
        return println!("skipped: English and Spanish aren't installed");
    }
    let out = translate("en", "es", &["Good morning.".into(), "The cat sleeps.".into()]).unwrap();
    assert!(out[0].to_lowercase().contains("buenos días") && out[1].to_lowercase().contains("gato"), "{out:?}");
    println!("translated: {out:?}");
}

fn main() {
    std::thread::spawn(|| std::process::exit(i32::from(std::panic::catch_unwind(check).is_err())));
    // SAFETY: called once, on the main thread; the process ends from the other thread.
    unsafe { CFRunLoopRun() }
}
