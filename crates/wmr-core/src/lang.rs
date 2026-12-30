//! Languages in file names.

/// Two-letter code, three-letter codes, English name.
const TABLE: &[(&str, &[&str], &str)] = &[
    ("en", &["eng"], "english"),
    ("es", &["spa", "esp", "lat"], "spanish"),
    ("fr", &["fre", "fra"], "french"),
    ("de", &["ger", "deu"], "german"),
    ("it", &["ita"], "italian"),
    ("pt", &["por", "ptb", "pob"], "portuguese"),
    ("nl", &["dut", "nld"], "dutch"),
    ("sv", &["swe"], "swedish"),
    ("no", &["nor", "nob"], "norwegian"),
    ("da", &["dan"], "danish"),
    ("fi", &["fin"], "finnish"),
    ("pl", &["pol"], "polish"),
    ("ru", &["rus"], "russian"),
    ("uk", &["ukr"], "ukrainian"),
    ("cs", &["cze", "ces"], "czech"),
    ("sk", &["slo", "slk"], "slovak"),
    ("hu", &["hun"], "hungarian"),
    ("ro", &["rum", "ron"], "romanian"),
    ("bg", &["bul"], "bulgarian"),
    ("el", &["gre", "ell"], "greek"),
    ("tr", &["tur"], "turkish"),
    ("ar", &["ara"], "arabic"),
    ("he", &["heb"], "hebrew"),
    ("fa", &["per", "fas"], "persian"),
    ("hi", &["hin"], "hindi"),
    ("ja", &["jpn"], "japanese"),
    ("ko", &["kor"], "korean"),
    ("zh", &["chi", "zho", "zht", "zhs"], "chinese"),
    ("th", &["tha"], "thai"),
    ("vi", &["vie"], "vietnamese"),
    ("id", &["ind"], "indonesian"),
    ("hr", &["hrv"], "croatian"),
    ("sr", &["srp", "scc"], "serbian"),
    ("sl", &["slv"], "slovenian"),
    ("et", &["est"], "estonian"),
    ("lv", &["lav"], "latvian"),
    ("lt", &["lit"], "lithuanian"),
    ("ca", &["cat"], "catalan"),
    ("is", &["ice", "isl"], "icelandic"),
    ("ms", &["may", "msa"], "malay"),
];

/// The two-letter code for a code or English name.
pub fn code(word: &str) -> Option<&'static str> {
    let w = word.trim().to_lowercase();
    let base = w.split(['-', '_']).next().unwrap_or("");
    TABLE.iter().find(|(two, three, name)| *two == base || three.contains(&base) || *name == w).map(|t| t.0)
}

pub fn three(two: &str) -> &str {
    TABLE.iter().find(|t| t.0 == two).map_or(two, |t| t.1[0])
}

pub fn name(two: &str) -> String {
    TABLE.iter().find(|t| t.0 == two).map_or_else(|| two.to_owned(), |t| crate::text::capital(t.2))
}

pub fn all() -> impl Iterator<Item = (&'static str, String)> {
    TABLE.iter().map(|t| (t.0, crate::text::capital(t.2)))
}
