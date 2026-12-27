//! Lecture des flux RSS et Atom : titres et adresses, rien d'autre. Le reste du XML est ignoré.

pub const MAX_ITEMS: usize = 20;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Feed {
    pub title: String,
    /// Titre, adresse.
    pub items: Vec<(String, String)>,
    pub error: String,
}

pub fn parse(body: &[u8]) -> Feed {
    let failed = |error: &str| Feed { error: error.into(), ..Feed::default() };
    if body.is_empty() {
        return failed("Pas de réponse.");
    }
    let text = String::from_utf8_lossy(body);
    let tag = if text.contains("<item") { "item" } else { "entry" };
    let head = text.split(&format!("<{tag}")).next().unwrap_or_default();
    let mut items = Vec::new();
    let mut rest = text.as_ref();
    while let Some((_, inside, after)) = element(rest, tag) {
        rest = after;
        let url = link(inside);
        if let Some(url) = url.filter(|u| u.starts_with("https://") || u.starts_with("http://")) {
            let title = element(inside, "title").map(|e| plain(e.1)).unwrap_or_default();
            items.push((if title.is_empty() { url.clone() } else { title }, url));
        }
        if items.len() >= MAX_ITEMS {
            break;
        }
    }
    if items.is_empty() {
        return failed("Cette adresse n’est pas un flux RSS ou Atom.");
    }
    Feed { title: element(head, "title").map(|e| plain(e.1)).unwrap_or_default(), items, error: String::new() }
}

/// Premier élément `name` : ses attributs, son contenu et ce qui le suit.
fn element<'a>(text: &'a str, name: &str) -> Option<(&'a str, &'a str, &'a str)> {
    let open = format!("<{name}");
    let mut from = 0;
    loop {
        let at = from + text[from..].find(&open)? + open.len();
        from = at;
        // « <item » ne doit pas trouver « <items> ».
        if !text[at..].starts_with(|c: char| c == '>' || c == '/' || c.is_whitespace()) {
            continue;
        }
        let end = at + text[at..].find('>')?;
        let attributes = &text[at..end];
        let after = &text[end + 1..];
        if attributes.ends_with('/') {
            return Some((attributes, "", after));
        }
        let close = format!("</{name}>");
        let stop = after.find(&close)?;
        return Some((attributes, &after[..stop], &after[stop + close.len()..]));
    }
}

/// Atom met l'adresse dans un attribut, et peut en donner plusieurs : celle de l'article passe d'abord.
fn link(inside: &str) -> Option<String> {
    let mut rest = inside;
    let mut first = None;
    while let Some((attributes, content, after)) = element(rest, "link") {
        rest = after;
        let url = attribute(attributes, "href").map_or_else(|| plain(content), plain);
        if url.is_empty() {
            continue;
        }
        if attribute(attributes, "rel").is_none_or(|rel| rel == "alternate") {
            return Some(url);
        }
        first = first.or(Some(url));
    }
    first
}

fn attribute<'a>(attributes: &'a str, name: &str) -> Option<&'a str> {
    let at = attributes.find(&format!(" {name}="))? + name.len() + 2;
    let quote = attributes[at..].chars().next().filter(|c| *c == '"' || *c == '\'')?;
    attributes[at + 1..].split(quote).next()
}

/// Texte lisible : sections CDATA ouvertes, balises retirées, caractères codés traduits.
fn plain(raw: &str) -> String {
    let raw = raw.trim();
    let text = raw.strip_prefix("<![CDATA[").and_then(|r| r.strip_suffix("]]>"));
    // Hors CDATA, une balise HTML arrive codée : « &lt;b&gt; ».
    let decoded = text.map_or_else(|| decode(raw), str::to_owned);
    let mut out = String::new();
    let mut tag = false;
    for c in decoded.chars() {
        match c {
            '<' => tag = true,
            '>' if tag => tag = false,
            _ if !tag => out.push(c),
            _ => {}
        }
    }
    let out = decode(&out).split_whitespace().collect::<Vec<_>>().join(" ");
    out.chars().take(300).collect()
}

fn decode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out += &rest[..at];
        rest = &rest[at..];
        let found = rest[1..].find(';').filter(|n| *n <= 8).and_then(|end| {
            let name = &rest[1..=end];
            let c = match name {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                "nbsp" => ' ',
                _ => {
                    let code = name.strip_prefix('#')?;
                    let code = match code.strip_prefix(['x', 'X']) {
                        Some(hex) => u32::from_str_radix(hex, 16),
                        None => code.parse(),
                    };
                    char::from_u32(code.ok()?).filter(|c| !c.is_control())?
                }
            };
            Some((c, end + 2))
        });
        let (c, skip) = found.unwrap_or(('&', 1));
        out.push(c);
        rest = &rest[skip..];
    }
    out + rest
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_rss_and_atom() {
        let rss = r#"<?xml version="1.0"?><rss><channel><title>Le Journal</title><link>https://j.fr/</link><items/>
            <item><title><![CDATA[L'été & <b>le</b> vent]]></title><link>https://j.fr/a?x=1&amp;y=2</link></item>
            <item><title>&lt;i&gt;Deux&lt;/i&gt; &#233;t&#xE9;s</title><link>https://j.fr/b</link></item>
            <item><title>Piège</title><link>javascript:alert(1)</link></item></channel></rss>"#;
        let feed = parse(rss.as_bytes());
        assert_eq!(feed.title, "Le Journal");
        let items: Vec<(&str, &str)> = feed.items.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
        assert_eq!(items, [("L'été & le vent", "https://j.fr/a?x=1&y=2"), ("Deux étés", "https://j.fr/b")]);

        let atom = r#"<feed><title>Blog</title><entry><link rel="edit" href="https://b.fr/e"/><link rel="alternate" href='https://b.fr/1'/><title type="html">Un</title></entry></feed>"#;
        assert_eq!(parse(atom.as_bytes()).items, [("Un".into(), "https://b.fr/1".into())]);
    }

    #[test]
    fn broken_feeds_say_so() {
        for body in
            ["", "<html>rien</html>", "<item", "<item>", "<item><link>", "é<item é", "<item><title>&#xD800;&&;</item>"]
        {
            assert!(!parse(body.as_bytes()).error.is_empty(), "{body}");
        }
    }
}
