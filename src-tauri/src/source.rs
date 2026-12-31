//! Extract text fields from the response already in hand. No external JSON-LD
//! contexts, embeds or linked objects are resolved.
use super::{json, library, s, short, Html, Selector, Url, V};

/// Read more than a card shows, then keep the facts that help to choose what to open.
const LIMIT: usize = 16;
const LEAD: [&str; 8] = [
    "Stars ",
    "License ",
    "Language ",
    "Price ",
    "~",
    "Duration ",
    "Version ",
    "Dimensions ",
];
pub(super) fn rank(facts: &mut Vec<String>) {
    facts.sort_by_key(|f| !LEAD.iter().any(|p| f.starts_with(p)));
    facts.truncate(8);
}

fn scalar(value: &V) -> Option<String> {
    match value {
        V::String(text) if !text.trim().is_empty() => Some(short(text, 100)),
        V::Number(n) => Some(n.to_string()),
        V::Object(map) => map.get("name").and_then(scalar),
        V::Array(values) => values.first().and_then(scalar),
        _ => None,
    }
}

pub(super) fn add(facts: &mut Vec<String>, label: &str, value: &V) {
    if facts.len() >= LIMIT || facts.iter().any(|f| f.starts_with(label)) {
        return;
    }
    if let Some(mut v) = scalar(value) {
        if label == "Published " && v.as_bytes().get(10) == Some(&b'T') {
            v.truncate(10)
        }
        facts.push(format!("{label}{v}"))
    }
}

/// Clock notation reads well and still works with the duration filter.
pub(super) fn duration(facts: &mut Vec<String>, value: &V) {
    if let Some(v) = scalar(value) {
        let v = match library::duration(&v.replace("P0DT", "PT")) {
            Some(0) => return,
            Some(t) if t >= 3600 => format!("{}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60),
            Some(t) => format!("{}:{:02}", t / 60, t % 60),
            None => v,
        };
        add(facts, "Duration ", &V::String(v));
    }
}

pub(super) fn reading_time(facts: &mut Vec<String>, words: u64) {
    if words >= 100 && !facts.iter().any(|f| f.starts_with('~')) {
        facts.push(format!("~{} min read", words.div_ceil(220)))
    }
}

/// Facts and whether the file is a picture. None means that it is something else, such as HTML.
pub(super) fn file(bytes: &[u8]) -> Option<(Vec<String>, bool)> {
    if bytes.starts_with(b"%PDF-") {
        let mut facts = vec!["PDF".into()];
        facts.extend(pages(&String::from_utf8_lossy(bytes)).map(|n| format!("Pages {n}")));
        return Some((facts, false));
    }
    if let Some(facts) = design(bytes) {
        return Some((facts, false));
    }
    if !(bytes.starts_with(b"\x89PNG")
        || bytes.starts_with(b"\xff\xd8")
        || bytes.starts_with(b"GIF8")
        || bytes.get(8..12) == Some(b"WEBP"))
    {
        return None;
    }
    let mut facts = vec![];
    if let Ok(reader) = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format() {
        let format = reader.format().map(|f| f.extensions_str()[0]);
        if let Ok((w, h)) = reader.into_dimensions() {
            facts.push(format!("{w} × {h} px"));
            facts.extend(format.map(|f| format!("Format {}", f.to_uppercase())));
        }
    }
    Some((facts, true))
}

// Read headers only. Never execute PostScript or load external SVG references.
fn design(bytes: &[u8]) -> Option<Vec<String>> {
    let dimensions = |name: &str, w: u32, h: u32| {
        let mut facts = vec![format!("Design {name}")];
        if w > 0 && h > 0 {
            facts.push(format!("{w} × {h} px"));
        }
        facts
    };
    let side = |at: usize| u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap());
    if bytes.starts_with(b"8BPS") && bytes.len() >= 26 {
        return Some(dimensions("Photoshop", side(18), side(14)));
    }
    if bytes.starts_with(b"gimp xcf ") && bytes.len() >= 26 && bytes[13] == 0 {
        return Some(dimensions("GIMP", side(14), side(18)));
    }
    if bytes.starts_with(b"%!PS-Adobe-") {
        let header = bytes.split(|&c| c == b'\n' || c == b'\r').next()?;
        if std::str::from_utf8(header).ok()?.contains(" EPSF-") {
            return Some(vec!["Design EPS".into()]);
        }
    }
    let mut xml = std::str::from_utf8(bytes.get(..8192).unwrap_or(bytes))
        .ok()?
        .trim_start_matches('\u{feff}')
        .trim_start();
    if xml.starts_with("<?xml ") {
        xml = xml.split_once("?>")?.1.trim_start();
    }
    while xml.starts_with("<!--") {
        xml = xml.split_once("-->")?.1.trim_start();
    }
    if !xml
        .strip_prefix("<svg")?
        .starts_with([' ', '\t', '\n', '\r', '>', '/'])
    {
        return None;
    }
    let (start, _) = xml.split_once('>')?;
    let doc = Html::parse_fragment(&format!("{start}></svg>"));
    let root = doc.select(&Selector::parse("svg").unwrap()).next()?;
    let px = |attr| {
        root.value()
            .attr(attr)
            .and_then(|v| v.trim().trim_end_matches("px").parse().ok())
            .unwrap_or(0)
    };
    Some(dimensions("SVG", px("width"), px("height")))
}

// ponytail: finds plain page trees only. Compressed object streams need a PDF parser.
fn pages(pdf: &str) -> Option<u64> {
    let number = |dict: &str, key: &str| {
        dict.split(key).skip(1).find_map(|rest| {
            let rest = rest.trim_start();
            let end = rest.find(|c: char| !c.is_ascii_digit())?;
            rest[..end].parse::<u64>().ok().filter(|n| *n > 0)
        })
    };
    let first = pdf.split("endobj").next()?;
    if first.contains("/Linearized") {
        return number(first, "/N");
    }
    // The download limit can cut off the root, which holds the total.
    if !pdf.trim_end().ends_with("%%EOF") {
        return None;
    }
    pdf.split("endobj")
        .filter(|o| o.contains("/Type /Pages") || o.contains("/Type/Pages"))
        .filter_map(|o| number(o, "/Count"))
        .max()
}

/// The public embed service has no duration or date, but the video's own page does.
pub(super) fn video(facts: &mut Vec<String>, page: &Html, u: &Url) {
    for fact in super::page_facts(page, u) {
        for label in ["Duration ", "Published "] {
            if let Some(value) = fact.strip_prefix(label) {
                add(facts, label, &json!(value))
            }
        }
    }
}

fn details(item: &V, facts: &mut Vec<String>) {
    let kind = match &item["@type"] {
        V::Array(kinds) => kinds.first().and_then(V::as_str).unwrap_or(""),
        _ => s(item, "@type"),
    };
    match kind.rsplit('/').next().unwrap_or_default() {
        "Product" | "ProductGroup" => {
            let offer = item["offers"]
                .as_array()
                .and_then(|o| o.first())
                .unwrap_or(&item["offers"]);
            if let Some(price) = scalar(&offer["price"]).or_else(|| scalar(&offer["lowPrice"])) {
                let amount = format!("{price} {}", s(offer, "priceCurrency"));
                add(facts, "Price ", &json!(amount.trim()))
            }
            add(facts, "Brand ", &item["brand"]);
            add(facts, "SKU ", &item["sku"]);
            if let Some(v) = s(offer, "availability")
                .rsplit('/')
                .next()
                .filter(|v| !v.is_empty())
            {
                add(facts, "Availability ", &V::String(v.into()))
            }
        }
        "VideoObject" | "PodcastEpisode" | "PodcastSeries" | "AudioObject" => {
            add(facts, "Series ", &item["partOfSeries"]);
            add(facts, "Episode ", &item["episodeNumber"]);
            duration(facts, &item["duration"]);
            add(facts, "Channel · ", &item["publisher"]);
        }
        "SoftwareSourceCode" | "TechArticle" | "SoftwareApplication" | "APIReference" => {
            add(facts, "Language ", &item["programmingLanguage"]);
            add(facts, "Version ", &item["softwareVersion"]);
            add(facts, "Version ", &item["version"]);
            add(facts, "Runtime ", &item["runtimePlatform"]);
        }
        "ScholarlyArticle" | "MedicalScholarlyArticle" => {
            add(facts, "Abstract · ", &item["abstract"]);
            add(facts, "Journal · ", &item["isPartOf"]);
            add(facts, "Pages ", &item["pagination"]);
        }
        "ImageObject" | "VisualArtwork" => {
            let side = |k: &str| {
                let v = scalar(&item[k])?;
                v.trim_end_matches("px").trim().parse::<u32>().ok()
            };
            if let (Some(w), Some(h)) = (side("width"), side("height")) {
                add(facts, "Dimensions ", &V::String(format!("{w} × {h} px")))
            }
            add(facts, "Format ", &item["encodingFormat"]);
            add(facts, "Design ", &item["artMedium"]);
        }
        "Article" | "BlogPosting" | "NewsArticle" => {
            let seconds = library::duration(s(item, "timeRequired")).unwrap_or(0) as u64;
            reading_time(facts, seconds.div_ceil(60).saturating_mul(220));
            reading_time(
                facts,
                scalar(&item["wordCount"])
                    .and_then(|n| n.parse().ok())
                    .unwrap_or(0),
            );
        }
        "SocialMediaPosting" | "DiscussionForumPosting" => {
            add(facts, "Replies ", &item["commentCount"])
        }
        _ => return,
    }
    add(facts, "By ", &item["author"]);
    add(facts, "Published ", &item["datePublished"]);
    add(facts, "Published ", &item["uploadDate"]);
    add(facts, "License ", &item["license"]);
}

pub(super) fn enrich(page: &Html, facts: &mut Vec<String>) {
    // Cap both parsed bytes and objects independently of the response limit.
    let mut remaining = 128 * 1024;
    for tag in page
        .select(&Selector::parse("script[type='application/ld+json']").unwrap())
        .take(12)
    {
        if facts.len() >= LIMIT {
            break;
        }
        let Some(text) = tag.text().next() else {
            continue;
        };
        if text.len() > remaining {
            continue;
        }
        remaining -= text.len();
        let Ok(root) = serde_json::from_str::<V>(text) else {
            continue;
        };
        let nodes = root.as_array().or_else(|| root["@graph"].as_array());
        if let Some(nodes) = nodes {
            for item in nodes.iter().take(16) {
                details(item, facts);
                if facts.len() >= LIMIT {
                    break;
                }
            }
        } else {
            details(&root, facts);
            if let Some(entity) = root.get("mainEntity") {
                details(entity, facts)
            }
        }
    }
    for code in page
        .select(&Selector::parse("pre code[class],pre[class],code[data-language]").unwrap())
        .take(8)
    {
        let e = code.value();
        let syntax = e.attr("data-language").or_else(|| {
            e.classes().find_map(|name| {
                name.strip_prefix("language-")
                    .or_else(|| name.strip_prefix("lang-"))
            })
        });
        if let Some(lang) = syntax.filter(|v| {
            v.len() <= 32
                && !v.is_empty()
                && v.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"+#.-_".contains(&b))
        }) {
            add(facts, "Syntax · ", &V::String(lang.into()));
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{clean, page_facts, video_facts};
    fn parse(raw: &str) -> Vec<String> {
        page_facts(&Html::parse_document(raw), &clean("example.org").unwrap())
    }
    #[test]
    fn structured_products_and_podcasts() {
        assert_eq!(
            parse(
                r#"<script type="application/ld+json">{"@graph":[{"@type":"Product","brand":{"name":"Acme"},"offers":[{"price":0,"priceCurrency":"EUR","availability":"https://schema.org/InStock"}]}]}</script>"#
            ),
            ["Price 0 EUR", "Brand Acme", "Availability InStock"]
        );
        assert_eq!(
            parse(
                r#"<script type="application/ld+json">[{"@type":"PodcastEpisode","partOfSeries":{"name":"Design Notes"},"episodeNumber":8,"duration":"PT31M","publisher":{"name":"Lab"}}]</script>"#
            ),
            [
                "Duration 31:00",
                "Series Design Notes",
                "Episode 8",
                "Channel · Lab"
            ]
        );
    }
    #[test]
    fn documents_design_and_research() {
        assert_eq!(
            parse(
                r#"<script type="application/ld+json">{"@type":"TechArticle","version":"2.4","author":[{"name":"Ada"}]}</script><pre><code class="language-c++">int n;</code></pre>"#
            ),
            ["Version 2.4", "By Ada", "Syntax · c++"]
        );
        assert_eq!(
            parse(
                r#"<meta name="figma:file_type" content="Prototype"><script type="application/ld+json">{"@type":"ImageObject","width":900,"height":600}</script>"#
            ),
            ["Dimensions 900 × 600 px", "Design Prototype"]
        );
        assert_eq!(
            parse(
                r#"<script type="application/ld+json">{"mainEntity":{"@type":"ScholarlyArticle","abstract":"বাংলা","isPartOf":{"name":"Studies"}}}</script>"#
            ),
            ["Abstract · বাংলা", "Journal · Studies"]
        );
        assert_eq!(
            video_facts(
                &clean("youtu.be/abcdefghijk?start=5").unwrap(),
                &json!({"duration":45})
            ),
            ["Starts at 5 s", "Duration 0:45"]
        );
    }
    #[test]
    fn articles_threads_and_papers() {
        // Real pages give full timestamps and vary in how they spell types and sizes.
        for (raw, expected) in [
            (
                r#"<meta property="og:type" content="article"><script type="application/ld+json">{"@type":["https://schema.org/NewsArticle"],"timeRequired":"PT4M30S","wordCount":9000,"author":{"name":"Ada"},"datePublished":"2026-01-02T03:04:05Z"}</script>"#,
                &["~5 min read", "By Ada", "Published 2026-01-02", "article"][..],
            ),
            (
                r#"<script type="application/ld+json">{"@type":"BlogPosting","wordCount":"660"}</script>"#,
                &["~3 min read"],
            ),
            (
                r#"<script type="application/ld+json">{"@type":"Article","timeRequired":"9000000000000000000"}</script>"#,
                &["~83848836698679781 min read"],
            ),
            (
                r#"<script type="application/ld+json">{"@type":"DiscussionForumPosting","commentCount":7,"author":{"name":"Ada"}}</script>"#,
                &["Replies 7", "By Ada"],
            ),
            (
                r#"<meta property="og:type" content="website"><meta name="citation_author" content="Vaswani, Ashish"><meta name="citation_date" content="2017/06/12">"#,
                &["By Vaswani, Ashish", "Published 2017/06/12"],
            ),
            (
                r#"<meta name="docsearch:version" content="3.1"><script type="application/ld+json">{"@type":"ProductGroup","offers":{"lowPrice":"9.50","priceCurrency":"USD"}}</script>"#,
                &["Version 3.1", "Price 9.50 USD"],
            ),
            (
                r#"<script type="application/ld+json">{"@type":"ImageObject","width":"900px","height":{"value":600}}</script>"#,
                &[],
            ),
            (
                r#"<script type="application/ld+json">{"@type":"ImageObject","width":"900px","height":"600"}</script>"#,
                &["Dimensions 900 × 600 px"],
            ),
        ] {
            assert_eq!(parse(raw), expected, "{raw}");
        }
    }
    #[test]
    fn github_embedded_data() {
        let facts = |raw: &str| {
            page_facts(
                &Html::parse_document(raw),
                &clean("github.com/a/b").unwrap(),
            )
        };
        assert_eq!(
            facts(
                r#"<meta property="og:type" content="object"><script type="application/json" data-target="react-app.embeddedData">{"payload":{"sidebarAbout":{"stargazerCount":90597,"repo":{"license":{"spdxId":"MIT","name":"MIT License"}}}}}</script><article class="markdown-body"><p><img src="badge"></p><p>Web development</p></article>"#
            ),
            [
                "Stars · 90597",
                "License · MIT License",
                "README · Web development"
            ]
        );
        assert_eq!(
            facts(
                r#"<script data-target="react-app.embeddedData">{"payload":{"codeViewBlobLayoutRoute":{"blob":{"language":"Rust"}}}}</script>"#
            ),
            ["Language · Rust"]
        );
        assert!(
            facts(r#"<script data-target="react-app.embeddedData">{"payload":null}</script>"#)
                .is_empty()
        );
    }
    #[test]
    fn video_page_adds_duration_and_date() {
        let u = clean("youtu.be/abcdefghijk").unwrap();
        let mut facts = video_facts(&u, &json!({"author_name":"Ada"}));
        // Consent and bot-check pages add nothing.
        video(
            &mut facts,
            &Html::parse_document("<title>Sign in</title>"),
            &u,
        );
        assert_eq!(facts, ["Channel · Ada"]);
        let page = Html::parse_document(
            r#"<meta property="og:type" content="video.other"><script type="application/ld+json">{"@type":"VideoObject","uploadDate":"2009-10-24T23:57:33-07:00"}</script><meta itemprop="duration" content="PT1H3M34S">"#,
        );
        video(&mut facts, &page, &u);
        assert_eq!(
            facts,
            ["Channel · Ada", "Duration 1:03:34", "Published 2009-10-24"]
        );
        assert_eq!(library::duration("1:03:34"), Some(3814));
    }
    #[test]
    fn design_headers() {
        let svg = br#"<?xml version="1.0"?><!-- drawing --><svg width="512px" height="96"><image href="https://example.org"/></svg>"#;
        assert_eq!(
            file(svg),
            Some((vec!["Design SVG".into(), "512 × 96 px".into()], false))
        );
        assert_eq!(
            design(b"<svg width='100%' height='50%'>").unwrap(),
            ["Design SVG"]
        );
        assert_eq!(design(b"<html><svg></svg>"), None);
        assert_eq!(design(b"<svgfoo>"), None);
        assert_eq!(
            design(b"%!PS-Adobe-3.0 EPSF-3.0\n").unwrap(),
            ["Design EPS"]
        );
        let xcf = b"gimp xcf v011\0\0\0\x02\0\0\0\x01\0\0\0\0\0";
        assert_eq!(design(xcf).unwrap(), ["Design GIMP", "512 × 256 px"]);
        for n in 0..xcf.len() {
            assert_eq!(design(&xcf[..n]), None);
        }
    }

    #[test]
    fn files() {
        let pdf = |raw: &str| file(raw.as_bytes()).unwrap().0;
        assert_eq!(
            pdf("%PDF-1.7\n1 0 obj <</Linearized 1/L 9/E 7/N 12/T 8>> endobj cut off"),
            ["PDF", "Pages 12"]
        );
        let tree = "%PDF-1.4\n1 0 obj <</Type /Outlines /Count 90>> endobj 2 0 obj <</Type /Pages /Count 3>> endobj 3 0 obj <</Type/Pages/Kids[2 0 R]/Count 5>> endobj trailer\n";
        assert_eq!(pdf(&format!("{tree}%%EOF\n")), ["PDF", "Pages 5"]);
        assert_eq!(pdf(tree), ["PDF"]);
        let mut psd = b"8BPS\0\x01\0\0\0\0\0\0\0\x03\0\0\x02\x58\0\0\x03\x20\0\x08\0\x03".to_vec();
        assert_eq!(
            file(&psd).unwrap(),
            (
                vec!["Design Photoshop".into(), "800 × 600 px".into()],
                false
            )
        );
        psd.truncate(20);
        assert_eq!(file(&psd), None);
        assert_eq!(
            file(include_bytes!("../icons/32x32.png")).unwrap(),
            (vec!["32 × 32 px".into(), "Format PNG".into()], true)
        );
        assert_eq!(file(b"\x89PNG broken").unwrap().0, Vec::<String>::new());
        assert_eq!(file(b"<html>"), None);
    }
    #[test]
    fn untrusted_markup_is_never_executed_or_resolved() {
        let raw = format!(
            r#"<script type="application/ld+json">invalid</script><script type="application/ld+json">{{"@type":"Product","sku":"{}"}}</script><script type="application/ld+json">{{"@context":"https://example.org","@type":"Unknown","author":"ignored"}}</script>"#,
            "x".repeat(130 * 1024)
        );
        assert!(parse(&raw).is_empty());
    }
}
