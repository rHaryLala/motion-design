//! Ce qu'on écrit en publiant un short : une présentation, où voir la vidéo entière, et des mots-clés.

use crate::dress::Dress;
use crate::shorts::Clip;

/// Des mots-clés tels qu'on les reçoit, séparés par des virgules ou des espaces, prêts à prendre un dièse.
pub fn tags(s: &str) -> Vec<String> {
    let comma = s.contains([',', ';', '،']);
    let cells: Vec<&str> = if comma { s.split([',', ';', '،']).collect() } else { s.split_whitespace().collect() };
    let mut out: Vec<String> = Vec::new();
    for t in cells.into_iter().map(tag).filter(|t| t.chars().any(char::is_alphabetic)) {
        if out.len() < 8 && t.chars().count() <= 40 && out.iter().all(|o| o.to_lowercase() != t.to_lowercase()) {
            out.push(t);
        }
    }
    out
}

/// « confiance en Dieu » : « ConfianceEnDieu ». Un dièse s'arrête au premier espace.
fn tag(s: &str) -> String {
    let words: Vec<&str> = s.split(|c: char| !c.is_alphanumeric() && c != '_').filter(|w| !w.is_empty()).collect();
    if let [one] = words[..] {
        return one.into();
    }
    let big = |w: &&str| {
        let mut c = w.chars();
        c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
    };
    words.iter().map(big).collect()
}

/// Les premières phrases d'un passage, sans son titre.
fn start(c: &Clip) -> String {
    const LONG: usize = 220;
    let text = c.text.trim();
    let rest = text.strip_prefix(c.hook.trim()).unwrap_or(text).trim();
    let mut out = String::new();
    for w in rest.split_whitespace() {
        if out.chars().count() + w.chars().count() > LONG {
            // Une phrase entière vaut mieux qu'un bout de plus.
            return match out.rfind(['.', '!', '?']) {
                Some(i) if i > 40 => out[..=i].into(),
                _ => out.trim_end_matches(|c: char| !c.is_alphanumeric()).to_string() + "…",
            };
        }
        out += if out.is_empty() { "" } else { " " };
        out += w;
    }
    out
}

/// Le texte à coller en publiant ce short.
pub fn text(d: &Dress, title: &str, c: &Clip) -> String {
    let some = |s: &str| (!s.trim().is_empty()).then(|| s.split_whitespace().collect::<Vec<_>>().join(" "));
    let say = match some(&c.note) {
        Some(n) => Some(n),
        None => some(&start(c)).map(|s| format!("« {s} »")),
    };
    let who: Vec<String> = [&d.speaker, &d.house].into_iter().filter_map(|s| some(s)).collect();
    let whole = some(&d.ending).map(|e| {
        let e = e.trim_end_matches(['.', ':', ' ']).to_string();
        match (some(&d.link), some(&d.channel)) {
            (Some(l), _) => format!("▶ {e} : {l}"),
            (None, Some(n)) if !e.contains(&n) => format!("▶ {e}, sur la chaîne {n}"),
            _ => format!("▶ {e}"),
        }
    });
    let mut keys = c.tags.clone();
    keys.extend(Some(tag(&d.house)).filter(|t| !t.is_empty() && t.chars().count() <= 40));
    let mut seen: Vec<String> = Vec::new();
    for k in keys {
        if seen.iter().all(|s| s.to_lowercase() != k.to_lowercase()) {
            seen.push(k);
        }
    }
    let keys = (!seen.is_empty()).then(|| seen.iter().map(|k| format!("#{k}")).collect::<Vec<_>>().join(" "));
    let who = (!who.is_empty()).then(|| who.join(" · "));
    let last = match (who, whole) {
        (Some(a), Some(b)) => Some(format!("{a}\n{b}")),
        (a, b) => a.or(b),
    };
    [some(title), say, last, keys].into_iter().flatten().collect::<Vec<_>>().join("\n\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clip(hook: &str, text: &str) -> Clip {
        Clip { from: 0.0, to: 20.0, cuts: vec![], hook: hook.into(), text: text.into(), why: vec![], score: 0.0, mended: vec![], note: String::new(), tags: vec![] }
    }

    #[test]
    fn keywords_become_tags() {
        assert_eq!(tags("#foi, confiance en Dieu, foi ; Éternité"), ["foi", "ConfianceEnDieu", "Éternité"]);
        assert_eq!(tags("#foi #espoir"), ["foi", "espoir"]);
        assert!(tags(" , 12, -- ").is_empty());
    }

    #[test]
    fn the_text_says_where_the_whole_video_is() {
        let mut d = Dress { speaker: "Hery".into(), ..Dress::zurcher() };
        let mut c = clip("Tu n'es jamais seul.", "Tu n'es jamais seul. Quand tout le monde part, il reste.");
        assert_eq!(
            text(&d, "Tu n'es jamais seul", &c),
            "Tu n'es jamais seul\n\n« Quand tout le monde part, il reste. »\n\nHery · Université Adventiste Zurcher\n▶ La vidéo intégrale est sur YouTube\n\n#UniversitéAdventisteZurcher"
        );
        d.channel = "UAZ Média".into();
        assert!(text(&d, "", &c).contains("est sur YouTube, sur la chaîne UAZ Média"));
        d.link = " https://youtu.be/abc ".into();
        (c.note, c.tags) = ("Un message d'espoir.".into(), vec!["foi".into()]);
        let t = text(&d, "Titre", &c);
        assert!(t.contains("\n\nUn message d'espoir.\n\n") && t.contains("est sur YouTube : https://youtu.be/abc\n") && t.ends_with("#foi #UniversitéAdventisteZurcher"));
        // Rien de réglé, rien d'écrit : il reste le titre.
        let none = Dress { house: "".into(), speaker: "".into(), ending: "".into(), channel: "".into(), link: "".into(), ..d };
        assert_eq!(text(&none, "Titre", &clip("", "")), "Titre");
    }

    #[test]
    fn a_long_passage_is_cut_at_a_sentence() {
        let c = clip("Titre", &"Voici une phrase assez courte pour finir vite. ".repeat(12));
        let t = start(&c);
        assert!(t.ends_with("vite.") && t.chars().count() <= 221, "{t}");
        let t = start(&clip("", &"mot ".repeat(200)));
        assert!(t.ends_with("mot…") && t.chars().count() <= 222);
    }
}
