//! Images built into the binary (served at /img/<name>).
//! Pieces: Chessnut by Alexis Luengas (Apache-2.0), as served by Lichess. Classification icons: our own (static/img/classifications).

/// (file name, bytes, content type)
const FILES: &[(&str, &[u8], &str)] = &[
    (
        "bB.svg",
        include_bytes!("../static/img/pieces/bB.svg"),
        "image/svg+xml",
    ),
    (
        "bK.svg",
        include_bytes!("../static/img/pieces/bK.svg"),
        "image/svg+xml",
    ),
    (
        "bN.svg",
        include_bytes!("../static/img/pieces/bN.svg"),
        "image/svg+xml",
    ),
    (
        "bP.svg",
        include_bytes!("../static/img/pieces/bP.svg"),
        "image/svg+xml",
    ),
    (
        "bQ.svg",
        include_bytes!("../static/img/pieces/bQ.svg"),
        "image/svg+xml",
    ),
    (
        "bR.svg",
        include_bytes!("../static/img/pieces/bR.svg"),
        "image/svg+xml",
    ),
    (
        "wB.svg",
        include_bytes!("../static/img/pieces/wB.svg"),
        "image/svg+xml",
    ),
    (
        "wK.svg",
        include_bytes!("../static/img/pieces/wK.svg"),
        "image/svg+xml",
    ),
    (
        "wN.svg",
        include_bytes!("../static/img/pieces/wN.svg"),
        "image/svg+xml",
    ),
    (
        "wP.svg",
        include_bytes!("../static/img/pieces/wP.svg"),
        "image/svg+xml",
    ),
    (
        "wQ.svg",
        include_bytes!("../static/img/pieces/wQ.svg"),
        "image/svg+xml",
    ),
    (
        "wR.svg",
        include_bytes!("../static/img/pieces/wR.svg"),
        "image/svg+xml",
    ),
    (
        "best.svg",
        include_bytes!("../static/img/classifications/best.svg"),
        "image/svg+xml",
    ),
    (
        "blunder.svg",
        include_bytes!("../static/img/classifications/blunder.svg"),
        "image/svg+xml",
    ),
    (
        "brilliant.svg",
        include_bytes!("../static/img/classifications/brilliant.svg"),
        "image/svg+xml",
    ),
    (
        "critical.svg",
        include_bytes!("../static/img/classifications/critical.svg"),
        "image/svg+xml",
    ),
    (
        "excellent.svg",
        include_bytes!("../static/img/classifications/excellent.svg"),
        "image/svg+xml",
    ),
    (
        "forced.svg",
        include_bytes!("../static/img/classifications/forced.svg"),
        "image/svg+xml",
    ),
    (
        "inaccuracy.svg",
        include_bytes!("../static/img/classifications/inaccuracy.svg"),
        "image/svg+xml",
    ),
    (
        "mistake.svg",
        include_bytes!("../static/img/classifications/mistake.svg"),
        "image/svg+xml",
    ),
    (
        "miss.svg",
        include_bytes!("../static/img/classifications/miss.svg"),
        "image/svg+xml",
    ),
    (
        "okay.svg",
        include_bytes!("../static/img/classifications/okay.svg"),
        "image/svg+xml",
    ),
    (
        "theory.svg",
        include_bytes!("../static/img/classifications/theory.svg"),
        "image/svg+xml",
    ),
];

/// Bytes and content type of an embedded image.
pub fn get(name: &str) -> Option<(&'static [u8], &'static str)> {
    FILES
        .iter()
        .find(|(file, _, _)| *file == name)
        .map(|&(_, bytes, kind)| (bytes, kind))
}

#[cfg(test)]
mod tests {
    use super::get;

    const CLASSES: [&str; 11] = [
        "brilliant",
        "critical",
        "best",
        "excellent",
        "okay",
        "inaccuracy",
        "mistake",
        "blunder",
        "miss",
        "theory",
        "forced",
    ];

    #[test]
    fn finds_pieces() {
        assert_eq!(get("wK.svg").unwrap().1, "image/svg+xml");
        assert_eq!(get("bP.svg").unwrap().1, "image/svg+xml");
    }

    #[test]
    fn every_classification_has_an_svg_icon() {
        for class in CLASSES {
            let (bytes, kind) = get(&format!("{class}.svg")).unwrap_or_else(|| panic!("{class}"));
            assert_eq!(kind, "image/svg+xml");
            let text = std::str::from_utf8(bytes).unwrap();
            assert!(text.starts_with("<svg") && text.trim_end().ends_with("</svg>"));
        }
    }

    #[test]
    fn no_png_icons_left() {
        for class in CLASSES.iter().chain(&["risky"]) {
            assert!(get(&format!("{class}.png")).is_none(), "{class}.png");
        }
    }

    #[test]
    fn unknown_or_sneaky_names_are_not_found() {
        assert!(get("../Cargo.toml").is_none());
        assert!(get("").is_none());
        assert!(get("nothing.svg").is_none());
    }
}
