//! The languages models know, and telling them apart from text (the engine doesn't always say which it heard).
use whatlang::{Detector, Lang};

/// Code and own name, for every language of the models offered.
pub const LANGUAGES: [(&str, &str); 102] = [
    ("af", "Afrikaans"),
    ("am", "አማርኛ"),
    ("ar", "العربية"),
    ("as", "অসমীয়া"),
    ("az", "Azərbaycan"),
    ("ba", "Башҡорт"),
    ("be", "Беларуская"),
    ("bg", "Български"),
    ("bn", "বাংলা"),
    ("bo", "བོད་སྐད་"),
    ("br", "Brezhoneg"),
    ("bs", "Bosanski"),
    ("ca", "Català"),
    ("cs", "Čeština"),
    ("cy", "Cymraeg"),
    ("da", "Dansk"),
    ("de", "Deutsch"),
    ("el", "Ελληνικά"),
    ("en", "English"),
    ("es", "Español"),
    ("et", "Eesti"),
    ("eu", "Euskara"),
    ("fa", "فارسی"),
    ("fi", "Suomi"),
    ("fil", "Filipino"),
    ("fo", "Føroyskt"),
    ("fr", "Français"),
    ("gl", "Galego"),
    ("gu", "ગુજરાતી"),
    ("ha", "Hausa"),
    ("haw", "ʻŌlelo Hawaiʻi"),
    ("he", "עברית"),
    ("hi", "हिन्दी"),
    ("hr", "Hrvatski"),
    ("ht", "Kreyòl Ayisyen"),
    ("hu", "Magyar"),
    ("hy", "Հայերեն"),
    ("id", "Indonesia"),
    ("is", "Íslenska"),
    ("it", "Italiano"),
    ("ja", "日本語"),
    ("jw", "Basa Jawa"),
    ("ka", "ქართული"),
    ("kk", "Қазақ тілі"),
    ("km", "ខ្មែរ"),
    ("kn", "ಕನ್ನಡ"),
    ("ko", "한국어"),
    ("la", "Latin"),
    ("lb", "Lëtzebuergesch"),
    ("ln", "Lingála"),
    ("lo", "ລາວ"),
    ("lt", "Lietuvių"),
    ("lv", "Latviešu"),
    ("mg", "Malagasy"),
    ("mi", "Māori"),
    ("mk", "Македонски"),
    ("ml", "മലയാളം"),
    ("mn", "Монгол"),
    ("mr", "मराठी"),
    ("ms", "Bahasa Melayu"),
    ("mt", "Malti"),
    ("my", "မြန်မာ"),
    ("nb", "Norsk bokmål"),
    ("ne", "नेपाली"),
    ("nl", "Nederlands"),
    ("nn", "Norsk nynorsk"),
    ("no", "Norsk"),
    ("oc", "Occitan"),
    ("pa", "ਪੰਜਾਬੀ"),
    ("pl", "Polski"),
    ("ps", "پښتو"),
    ("pt", "Português"),
    ("ro", "Română"),
    ("ru", "Русский"),
    ("sa", "संस्कृत भाषा"),
    ("sd", "سنڌي"),
    ("si", "සිංහල"),
    ("sk", "Slovenčina"),
    ("sl", "Slovenščina"),
    ("sn", "ChiShona"),
    ("so", "Soomaali"),
    ("sq", "Shqip"),
    ("sr", "Српски"),
    ("su", "Basa Sunda"),
    ("sv", "Svenska"),
    ("sw", "Kiswahili"),
    ("ta", "தமிழ்"),
    ("te", "తెలుగు"),
    ("tg", "Тоҷикӣ"),
    ("th", "ไทย"),
    ("tk", "Türkmen dili"),
    ("tl", "Tagalog"),
    ("tr", "Türkçe"),
    ("tt", "Татар"),
    ("uk", "Українська"),
    ("ur", "اردو"),
    ("uz", "O‘zbek"),
    ("vi", "Tiếng Việt"),
    ("yi", "ייִדיש"),
    ("yo", "Èdè Yorùbá"),
    ("yue", "廣東話"),
    ("zh", "中文"),
];

const KNOWN: [(Lang, &str); 65] = [
    (Lang::Eng, "en"),
    (Lang::Rus, "ru"),
    (Lang::Cmn, "zh"),
    (Lang::Spa, "es"),
    (Lang::Por, "pt"),
    (Lang::Ita, "it"),
    (Lang::Ben, "bn"),
    (Lang::Fra, "fr"),
    (Lang::Deu, "de"),
    (Lang::Ukr, "uk"),
    (Lang::Kat, "ka"),
    (Lang::Ara, "ar"),
    (Lang::Hin, "hi"),
    (Lang::Jpn, "ja"),
    (Lang::Heb, "he"),
    (Lang::Yid, "yi"),
    (Lang::Pol, "pl"),
    (Lang::Amh, "am"),
    (Lang::Jav, "jw"),
    (Lang::Kor, "ko"),
    (Lang::Nob, "no"),
    (Lang::Dan, "da"),
    (Lang::Swe, "sv"),
    (Lang::Fin, "fi"),
    (Lang::Tur, "tr"),
    (Lang::Nld, "nl"),
    (Lang::Hun, "hu"),
    (Lang::Ces, "cs"),
    (Lang::Ell, "el"),
    (Lang::Bul, "bg"),
    (Lang::Bel, "be"),
    (Lang::Mar, "mr"),
    (Lang::Kan, "kn"),
    (Lang::Ron, "ro"),
    (Lang::Slv, "sl"),
    (Lang::Hrv, "hr"),
    (Lang::Srp, "sr"),
    (Lang::Mkd, "mk"),
    (Lang::Lit, "lt"),
    (Lang::Lav, "lv"),
    (Lang::Est, "et"),
    (Lang::Tam, "ta"),
    (Lang::Vie, "vi"),
    (Lang::Urd, "ur"),
    (Lang::Tha, "th"),
    (Lang::Guj, "gu"),
    (Lang::Uzb, "uz"),
    (Lang::Pan, "pa"),
    (Lang::Aze, "az"),
    (Lang::Ind, "id"),
    (Lang::Tel, "te"),
    (Lang::Pes, "fa"),
    (Lang::Mal, "ml"),
    (Lang::Mya, "my"),
    (Lang::Nep, "ne"),
    (Lang::Sin, "si"),
    (Lang::Khm, "km"),
    (Lang::Tuk, "tk"),
    (Lang::Sna, "sn"),
    (Lang::Afr, "af"),
    (Lang::Lat, "la"),
    (Lang::Slk, "sk"),
    (Lang::Cat, "ca"),
    (Lang::Tgl, "tl"),
    (Lang::Hye, "hy"),
];

pub fn name(code: &str) -> Option<&'static str> {
    LANGUAGES.iter().find(|(c, _)| *c == base(code)).map(|(_, n)| *n)
}

/// Lower case and without accents, to compare words and to put them in order.
pub fn fold(text: &str) -> String {
    let plain = |c: char| match c {
        'á' | 'à' | 'â' | 'ä' | 'ã' | 'å' => 'a',
        'é' | 'è' | 'ê' | 'ë' => 'e',
        'í' | 'ì' | 'î' | 'ï' => 'i',
        'ó' | 'ò' | 'ô' | 'ö' | 'õ' => 'o',
        'ú' | 'ù' | 'û' | 'ü' => 'u',
        'ñ' => 'n',
        'ç' => 'c',
        c => c,
    };
    text.to_lowercase().chars().map(plain).collect()
}

/// "es" for "es-ES".
pub fn base(code: &str) -> &str {
    code.split('-').next().unwrap_or(code)
}

/// What a model calls a language: "es-ES" for "es", in a model that tells countries apart.
pub fn for_model<'a>(code: &str, model: &'a [String]) -> Option<&'a str> {
    let exact = model.iter().find(|l| *l == code);
    exact.or_else(|| model.iter().find(|l| base(l) == base(code))).map(String::as_str)
}

/// The languages of a model, without countries, in the order of their own names.
pub fn of_model(model: &[String]) -> Vec<(&'static str, &'static str)> {
    let mut all: Vec<_> = LANGUAGES.iter().copied().filter(|(c, _)| model.iter().any(|l| base(l) == *c)).collect();
    all.sort_by_key(|(_, name)| name.to_lowercase());
    all
}

/// The language of some text, among those a model knows, if there is enough of it to tell.
pub fn detect(text: &str, model: &[String]) -> Option<&'static str> {
    let allowed: Vec<_> = KNOWN.iter().filter(|(_, c)| model.iter().any(|l| base(l) == *c)).collect();
    let [_, _, ..] = allowed[..] else {
        return allowed.first().filter(|_| !text.trim().is_empty()).map(|(_, c)| *c); // it knows only one
    };
    let info = Detector::with_allowlist(allowed.iter().map(|(l, _)| *l).collect()).detect(text)?;
    let telling = !matches!(info.script(), whatlang::Script::Latin | whatlang::Script::Cyrillic);
    (telling || info.is_reliable()).then(|| KNOWN.iter().find(|(l, _)| *l == info.lang()).unwrap().1)
}

/// Chinese and Japanese are only timed word by word when the model is told the language.
pub fn needs_hint(code: &str) -> bool {
    matches!(code, "zh" | "ja")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn codes(all: &[&str]) -> Vec<String> {
        all.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn tells_languages_apart() {
        let es = "Por ejemplo, todos los años los alumnos de la escuela diseñan una página web acerca de su viaje.";
        let en = "Appropriate use of blogs can empower students to become more analytical and critical.";
        let all: Vec<String> = LANGUAGES.iter().map(|l| l.0.to_string()).collect();
        assert_eq!(detect(es, &all), Some("es"));
        assert_eq!(detect(en, &all), Some("en"));
        assert_eq!(detect("ロスB数が小さいほど、磁気判定に関して星の活性が低下するわけです。", &all), Some("ja"));
        assert_eq!(detect("", &all), None);
        assert_eq!(detect("Hi.", &codes(&["en"])), Some("en"));
    }

    #[test]
    fn finds_what_a_model_calls_a_language() {
        let model = codes(&["en-US", "es-ES", "es-US"]);
        assert_eq!(for_model("es", &model), Some("es-ES"));
        assert_eq!(for_model("es-US", &model), Some("es-US"));
        assert_eq!(for_model("fr", &model), None);
        assert_eq!(of_model(&model), [("en", "English"), ("es", "Español")]);
        assert_eq!(name("es-US"), Some("Español"));
    }
}
