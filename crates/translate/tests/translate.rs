//! Translates and gives titles for real, if this Mac can.
use transcriber_core::title::{clean, excerpt, shrinking};
use transcriber_translate::title;
use transcriber_translate::{Status, status, translate};

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRunLoopRun();
}

fn check() {
    titles();
    translations();
}

fn titles() {
    if title::status(Some("es")) != title::Status::Ready {
        return println!("skipped: there are no titles on this Mac ({:?})", title::status(Some("es")));
    }
    assert_eq!(title::status(Some("el")), title::Status::Language);
    let call = "Ana: Quería ver el presupuesto del trimestre, porque marketing se ha pasado un doce por ciento.\n\nYo: Ya lo vi. \
                Podemos recortar la campaña de enero.\n\nAna: Vale, y lo presentamos el jueves a dirección.";
    let long = format!("{call}{}", "\n\nYo: Seguimos con el presupuesto y con la campaña de enero.".repeat(3000));
    for said in [call, &long] {
        let answer = shrinking(60_000, |limit| title::suggest("es", &excerpt(said, limit))).unwrap();
        let title = clean(&answer, said).unwrap_or_else(|| panic!("{answer}"));
        let about = title.to_lowercase();
        assert!(["presupuesto", "campaña", "recort"].iter().any(|w| about.contains(w)), "{title}");
        println!("title: {title}");
    }
}

fn translations() {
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
