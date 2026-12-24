//! The design rules that a computer can check: readable text, no pink or violet,
//! and nothing that the web viewers of older phones don't understand.

const CSS: &str = include_str!("../../public/styles.css");
const HTML: &str = include_str!("../../public/index.html");
const JS: &str = include_str!("../../public/app.js");
const LOOK: &str = include_str!("../../public/look.js");

type Colour = [f64; 4];

/// Reads "#abc", "#aabbcc" and "rgb(1 2 3 / .4)".
fn colour(text: &str) -> Colour {
    let text = text.trim();
    if let Some(hex) = text.strip_prefix('#') {
        let long: String = if hex.len() == 3 { hex.chars().flat_map(|c| [c, c]).collect() } else { hex.to_owned() };
        let part = |i: usize| f64::from(u8::from_str_radix(&long[i..i + 2], 16).unwrap());
        return [part(0), part(2), part(4), 1.0];
    }
    let inner = text.strip_prefix("rgb(").and_then(|t| t.strip_suffix(')')).unwrap_or_else(|| panic!("not a colour: {text}"));
    let numbers: Vec<f64> = inner.split([' ', '/']).filter(|p| !p.is_empty()).map(|p| p.parse().unwrap()).collect();
    [numbers[0], numbers[1], numbers[2], *numbers.get(3).unwrap_or(&1.0)]
}

/// Every colour written in a piece of text.
fn colours(text: &str) -> Vec<Colour> {
    let mut found = Vec::new();
    for (at, _) in text.match_indices('#') {
        let hex: String = text[at + 1..].chars().take_while(char::is_ascii_hexdigit).collect();
        let whole = !text[at + 1 + hex.len()..].starts_with(|c: char| c.is_alphanumeric() || c == '-');
        if whole && (hex.len() == 3 || hex.len() == 6) {
            found.push(colour(&format!("#{hex}")));
        }
    }
    for (at, _) in text.match_indices("rgb(") {
        let end = at + text[at..].find(')').unwrap() + 1;
        if !text[at..end].contains("var") {
            found.push(colour(&text[at..end]));
        }
    }
    found
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Look {
    Light,
    Black,
    Grey,
}
use Look::{Black, Grey, Light};

/// What the page uses in this look. Grey takes what it doesn't say from black, and black from light.
fn value(look: Look, name: &str) -> &'static str {
    let light = CSS.find(":root {").unwrap();
    let black = CSS.find(":root.dark {").unwrap();
    let grey = CSS.find(":root.dark.grey {").unwrap();
    let find = |from: usize| {
        let block = &CSS[from..from + CSS[from..].find('}').unwrap()];
        block.split_once(&format!(" {name}: ")).map(|(_, rest)| rest.split(';').next().unwrap())
    };
    let places: &[usize] = match look {
        Light => &[light],
        Black => &[black, light],
        Grey => &[grey, black, light],
    };
    let found = places.iter().find_map(|at| find(*at)).unwrap_or_else(|| panic!("no {name}"));
    // One value can stand for another: "var(--fill)".
    found.strip_prefix("var(").map_or(found, |other| value(look, other.trim_end_matches(')')))
}

fn over(top: Colour, below: Colour) -> Colour {
    let mix = |i: usize| top[i] * top[3] + below[i] * (1.0 - top[3]);
    [mix(0), mix(1), mix(2), 1.0]
}

fn light_of(c: Colour) -> f64 {
    let part = |v: f64| {
        let v = v / 255.0;
        if v <= 0.040_45 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * part(c[0]) + 0.7152 * part(c[1]) + 0.0722 * part(c[2])
}

fn contrast(a: Colour, b: Colour) -> f64 {
    let (a, b) = (light_of(a), light_of(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

#[test]
fn text_is_readable_everywhere() {
    let mut low = Vec::new();
    for look in [Light, Black, Grey] {
        let get = |name: &str| colour(value(look, name));
        let mut check = |what: &str, text: Colour, behind: Colour, least: f64| {
            let c = contrast(text, behind);
            if c < least {
                low.push(format!("{what} ({look:?}): {c:.2}"));
            }
        };
        for ground in ["--bg", "--sheet", "--fill"] {
            for text in ["--ink", "--soft", "--danger"] {
                check(&format!("{text} on {ground}"), get(text), get(ground), 4.5);
            }
            check(&format!("--live on {ground}"), get("--live"), get(ground), 3.0);
        }
        check("a button", get("--on-button"), get("--button"), 4.5);
        check("a message", get("--on-toast"), get("--toast"), 4.5);
        check("progress", get("--live"), get("--track"), 3.0);
        check("a switch that is on", get("--on-button"), get("--live"), 3.0);
        check("a switch that is off", get("--knob"), get("--track"), if look == Light { 1.0 } else { 3.0 });
        check("the block that adds", get("--on-button"), get("--facet"), 4.5);
        check("a sheet", get("--float-soft"), get("--float"), 4.5);

        for bar in colours(value(look, "--bar")) {
            check("the bar", get("--ink"), bar, 4.5);
        }
        for group in colours(value(look, "--group")) {
            for text in ["--ink", "--soft", "--danger"] {
                check(&format!("{text} in a group"), get(text), group, 4.5);
            }
        }
        for button in colours(value(look, "--secondary")) {
            check("a quiet button", get("--ink"), button, 4.5);
            check("a button that deletes", get("--danger"), button, 4.5);
        }
        let veil = { let ink = get("--ink"); [ink[0], ink[1], ink[2], 0.07] };
        for glass in colours(value(look, "--float-glass")) {
            assert!(glass[3] >= 1.0, "sheets are solid");
            let ground = glass;
            for text in ["--ink", "--float-soft", "--float-danger"] {
                check(&format!("{text} on a floating sheet"), get(text), ground, 4.5);
            }
            check("a group on a floating sheet", get("--float-soft"), over(veil, ground), 4.5);
        }
    }
    assert!(low.is_empty(), "too little contrast:\n{}", low.join("\n"));
    assert!(CSS.contains(".float .group { background: rgb(var(--ink-rgb) / .07)"), "this test measures it");
}

#[test]
fn the_ground_is_the_same_everywhere() {
    // In the page, in the browser's bar and on Android's first screen.
    let grounds = [value(Light, "--bg"), value(Black, "--bg"), value(Grey, "--bg")];
    assert_eq!(grounds[1], "#000000", "pure black, so that the screen can switch itself off there");
    assert!(HTML.contains(&format!("content=\"{}\" media=\"(prefers-color-scheme: light)\"", grounds[0])));
    assert!(HTML.contains(&format!("content=\"{}\" media=\"(prefers-color-scheme: dark)\"", grounds[1])));
    assert!(LOOK.contains(&format!("on ? '{}' : black", grounds[2])));
    let night = include_str!("../../android/app/src/main/res/values-night/colors.xml").to_lowercase();
    let day = include_str!("../../android/app/src/main/res/values/colors.xml").to_lowercase();
    for (file, name, wanted) in [
        (&day, "canvas", grounds[0]), (&day, "canvas_grey", grounds[0]), (&day, "ink", value(Light, "--ink")),
        (&night, "canvas", grounds[1]), (&night, "canvas_grey", grounds[2]), (&night, "ink", value(Black, "--ink")),
    ] {
        assert!(file.contains(&format!("\"{name}\">{wanted}<")), "{name} should be {wanted}: {file}");
    }
    // The iPhone app has a file for each colour, with the light one first.
    for (file, light, dark) in [
        (include_str!("../../ios/App/Assets.xcassets/Canvas.colorset/Contents.json"), grounds[0], grounds[1]),
        (include_str!("../../ios/App/Assets.xcassets/CanvasGrey.colorset/Contents.json"), grounds[0], grounds[2]),
        (include_str!("../../ios/App/Assets.xcassets/Ink.colorset/Contents.json"), value(Light, "--ink"), value(Black, "--ink")),
    ] {
        let file: serde_json::Value = serde_json::from_str(file).unwrap();
        let said = [0, 1].map(|i| ["red", "green", "blue"].map(|c| file["colors"][i]["color"]["components"][c].as_str().unwrap().trim_start_matches("0x").to_lowercase()).concat());
        assert_eq!(said.map(|c| format!("#{c}")), [light.to_owned(), dark.to_owned()]);
    }
    // Before the stylesheet and without waiting, so there is no black flash before the grey.
    let (first, then) = (HTML.find("<script src=\"/look.js\"></script>").unwrap(), HTML.find("rel=\"stylesheet\"").unwrap());
    assert!(first < then);
    // Viewers from 2019 and 2020 don't tell the page that the phone is dark. The app does.
    assert!(!CSS.contains("prefers-color-scheme") && LOOK.contains("/ Night ElectromagnetPhone$/"));
    assert!(include_str!("../../android/app/src/main/java/app/electromagnet/MainActivity.java").contains("(night ? \" Night\" : \"\") + \" ElectromagnetPhone\""));
}

#[test]
fn nothing_blurs() {
    // Emulated phones with Android 13, 14 and 15 closed when something blurred what is behind it.
    for text in [CSS, HTML, JS, LOOK] {
        for heavy in ["backdrop-filter", "backdropFilter", "filter: ", "<filter", "feGaussianBlur", "clip-path: path"] {
            assert!(!text.contains(heavy), "{heavy}");
        }
    }
}

#[test]
fn nothing_that_moves_has_a_soft_shadow() {
    // The block that adds landed with one, and that closed emulated phones with Android 13 to 15.
    let soft = |shadow: &str| {
        let values: Vec<&str> = if let Some(name) = shadow.strip_prefix("var(").and_then(|v| v.strip_suffix(')')) {
            [Light, Black, Grey].map(|look| value(look, name)).to_vec()
        } else {
            vec![shadow]
        };
        // "0 12px 30px red": the third length is how soft it is. Shadows inside don't count.
        values.iter().flat_map(|v| v.split(", ")).filter(|one| !one.starts_with("inset")).any(|one| one.split(' ').nth(2).is_some_and(|blur| blur != "0"))
    };
    for rule in CSS.split('}').filter_map(|r| r.split_once('{')) {
        let (who, what) = (rule.0.trim().lines().last().unwrap_or(""), rule.1);
        for shadow in what.split("; ").filter_map(|v| v.trim().strip_prefix("box-shadow: ")) {
            assert!(!soft(shadow.trim_end_matches([';', ' '])) || who == ".bar", "{who} has a soft shadow: {shadow}");
        }
        assert!(who != ".bar" || !(what.contains("animation") || what.contains("transition")), "the bar has to stay still");
    }
}

#[test]
fn there_is_no_pink_or_violet_and_no_orange() {
    for (place, text) in [("styles.css", CSS), ("index.html", HTML), ("app.js", JS), ("look.js", LOOK), ("icon.svg", include_str!("../../public/icons/icon.svg")), ("manifest", include_str!("../../public/manifest.webmanifest")),
        ("Android", include_str!("../../android/app/src/main/res/values/colors.xml")), ("Android at night", include_str!("../../android/app/src/main/res/values-night/colors.xml"))] {
        for c in colours(text) {
            let (r, g, b) = (c[0] / 255.0, c[1] / 255.0, c[2] / 255.0);
            let (most, least) = (r.max(g).max(b), r.min(g).min(b));
            let spread = most - least;
            if spread < 0.12 {
                continue; // a grey
            }
            let hue = 60.0 * if most == r { ((g - b) / spread).rem_euclid(6.0) } else if most == g { (b - r) / spread + 2.0 } else { (r - g) / spread + 4.0 };
            assert!(!(250.0..345.0).contains(&hue), "{place}: {c:?} is pink or violet");
            assert!(!(14.0..65.0).contains(&hue), "{place}: {c:?} is orange or copper");
        }
    }
}

/// Width and height of a PNG picture. One with transparent parts is refused.
fn image_size(png: &[u8]) -> (u32, u32) {
    let number = |at: usize| u32::from_be_bytes(png[at..at + 4].try_into().unwrap());
    assert!(png[25] == 2 || png[25] == 3 && !png.windows(4).any(|w| w == b"tRNS"), "the icon can't be transparent");
    (number(16), number(20))
}

#[test]
fn the_icon_is_the_crystal_on_black() {
    let android = include_str!("../../android/app/src/main/res/mipmap-anydpi/ic_launcher.xml");
    assert!(android.contains("<background android:drawable=\"@android:color/black\" />"));
    let iphone = image_size(include_bytes!("../../ios/App/Assets.xcassets/AppIcon.appiconset/icon.png"));
    assert_eq!(iphone, (1024, 1024), "Apple wants it in this size, and cuts the corners itself");
    let svg = include_str!("../../public/icons/icon.svg");
    assert!(svg.contains("<rect width=\"64\" height=\"64\" rx=\"14.4\"/>"), "without a fill, that is black");
}

#[test]
fn older_web_viewers_understand_the_page() {
    // Android 10 came with Chrome 74, Android 11 with Chrome 83.
    for new in ["color-mix(", " inset:", "@layer", "@container", "container-type", "overflow-wrap: anywhere", ":is(", ":where(", ":has(", "translate:", "accent-color"] {
        assert!(!CSS.contains(new), "styles.css uses {new}");
    }
    // A value with var() in it is only looked at when it is used. By then the simpler one before it is forgotten.
    let mut plain = CSS.to_owned();
    while let Some(start) = plain.find("@supports ") {
        let end = start + plain[start..].find("\n}").unwrap();
        plain.replace_range(start..end, "");
    }
    for line in plain.lines().filter(|l| l.contains("var(")) {
        for value in line.split([';', '{']).filter(|v| v.contains("var(")) {
            assert!(!["dvh", "clamp(", "max(", " min("].iter().any(|n| value.contains(n)), "belongs in @supports: {value}");
        }
    }
    // There, a button can't be a grid.
    for line in CSS.lines().filter(|l| l.contains("display: grid")) {
        assert!([".swarm", ".viewer-body", ".toasts"].iter().any(|s| line.starts_with(s)), "is this a button? {line}");
    }
    for block in plain.split('{').skip(1).map(|b| b.split('}').next().unwrap()) {
        let mut seen: Vec<(&str, &str)> = Vec::new();
        for (name, value) in block.split(';').filter_map(|line| line.trim().split_once(": ")) {
            let new = ["dvh", "clamp(", "max(", "min(", "clip"].iter().any(|n| value.contains(n)) && !name.starts_with("clip-path") && name != "overflow-x";
            assert!(!new || seen.iter().any(|(n, _)| *n == name), "{name}: {value} needs a simpler value before it");
            seen.push((name, value));
        }
        let get = |name: &str| seen.iter().any(|(n, v)| *n == name || (name == "flex" && *n == "display" && *v == "flex"));
        assert!(!(get("flex") && get("gap")), "gaps between flex items need margins instead: {block}");
    }
    assert!(CSS.contains("@supports not (aspect-ratio: 1)"));
    assert!(CSS.contains("prefers-reduced-motion") && CSS.contains("prefers-reduced-transparency"));
    for new in ["?.", "??", ".at(", "replaceAll(", "structuredClone", "Object.hasOwn"] {
        assert!(!JS.contains(new) && !LOOK.contains(new), "a script uses {new}");
    }
}

#[test]
fn text_from_torrents_can_only_be_text() {
    for way in ["innerHTML", "outerHTML", "insertAdjacentHTML", "document.write", "eval(", "new Function", "DOMParser"] {
        assert!(!JS.contains(way) && !LOOK.contains(way), "a script uses {way}");
    }
    for way in [" style=", " onclick=", "javascript:", "<style", "https://", "http://"] {
        assert!(!HTML.contains(way), "index.html has {way}");
    }
    assert_eq!(HTML.matches("<script").count(), HTML.matches("<script src=\"/").count(), "every script is a file of ours");
}

#[test]
fn everything_the_page_shows_exists() {
    let public = std::path::Path::new("../public");
    for text in [HTML, include_str!("../../public/sw.js"), include_str!("../../public/manifest.webmanifest")] {
        for part in text.split(['"', '\'']).filter(|p| p.starts_with('/') && p.contains('.') && !p.contains(' ')) {
            assert!(public.join(&part[1..]).is_file(), "{part} is missing");
        }
    }
    for kind in ["video", "audio", "image", "book", "game", "disc", "other"] {
        assert!(public.join(format!("covers/{kind}.webp")).is_file(), "no cover for {kind}");
    }
    for name in HTML.split("data-icon=\"").skip(1).map(|p| p.split('"').next().unwrap()) {
        assert!(JS.contains(&format!("    {name}: [[")), "no icon called {name}");
    }
    let mut ids: Vec<&str> = HTML.split(" id=\"").skip(1).map(|p| p.split('"').next().unwrap()).collect();
    let all = ids.len();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), all, "an id is used twice");
    for id in JS.split("$('#").skip(1).map(|p| p.split(['\'', ' ', '.', '[', '>']).next().unwrap()).filter(|id| !id.is_empty()) {
        assert!(ids.contains(&id), "nothing is called #{id}");
    }
}
