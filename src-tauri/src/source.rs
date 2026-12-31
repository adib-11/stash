//! Extract text fields from the response already in hand. No external JSON-LD
//! contexts, embeds or linked objects are resolved.
use super::{s, short, Html, Selector, V};

fn scalar(value: &V) -> Option<String> {
    match value {
        V::String(text) if !text.trim().is_empty() => Some(short(text, 100)),
        V::Number(n) => Some(n.to_string()),
        V::Object(map) => map.get("name").and_then(scalar),
        V::Array(values) => values.first().and_then(scalar),
        _ => None,
    }
}

fn add(facts: &mut Vec<String>, label: &str, value: &V) {
    if facts.len() >= 8 || facts.iter().any(|f| f.starts_with(label)) {
        return;
    }
    if let Some(v) = scalar(value) {
        facts.push(format!("{label}{v}"))
    }
}

pub(super) fn duration(facts: &mut Vec<String>, value: &V) {
    if let Some(mut v) = scalar(value) {
        if v.parse::<u64>().is_ok() {
            v.push_str(" s")
        }
        add(facts, "Duration ", &V::String(v));
    }
}

fn details(item: &V, facts: &mut Vec<String>) {
    let kind = match &item["@type"] {
        V::Array(kinds) => kinds.first().and_then(V::as_str).unwrap_or(""),
        _ => s(item, "@type"),
    };
    match kind {
        "Product" => {
            let offer = item["offers"]
                .as_array()
                .and_then(|o| o.first())
                .unwrap_or(&item["offers"]);
            if let Some(price) = scalar(&offer["price"]) {
                let amount = format!("{price} {}", s(offer, "priceCurrency"));
                if !facts.iter().any(|f| f == amount.trim()) {
                    add(facts, "Price ", &V::String(amount))
                }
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
        "VideoObject" | "PodcastEpisode" | "AudioObject" => {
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
            if let (Some(w), Some(h)) = (item["width"].as_u64(), item["height"].as_u64()) {
                add(facts, "Dimensions ", &V::String(format!("{w} × {h} px")))
            }
            add(facts, "Format ", &item["encodingFormat"]);
            add(facts, "Design ", &item["artMedium"]);
        }
        "Article" | "BlogPosting" | "NewsArticle" => {
            add(facts, "Reading time ", &item["timeRequired"])
        }
        _ => return,
    }
    add(facts, "By ", &item["author"]);
    add(facts, "Published ", &item["datePublished"]);
    add(facts, "License ", &item["license"]);
}

pub(super) fn enrich(page: &Html, facts: &mut Vec<String>) {
    // Cap both parsed bytes and objects independently of the response limit.
    let mut remaining = 128 * 1024;
    for tag in page
        .select(&Selector::parse("script[type='application/ld+json']").unwrap())
        .take(12)
    {
        if facts.len() >= 8 {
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
                if facts.len() >= 8 {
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
    use crate::{clean, json, page_facts, video_facts};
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
                "Series Design Notes",
                "Episode 8",
                "Duration PT31M",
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
            ["Design Prototype", "Dimensions 900 × 600 px"]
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
            ["Starts at 5 s", "Duration 45 s"]
        );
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
