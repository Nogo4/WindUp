//! Finding an application by typing part of its name.

use super::App;

/// The applications matching `query`, best first, as indices into `apps`. Equally good ones
/// keep their order. Everything matches an empty query.
pub fn search(apps: &[App], query: &str) -> Vec<usize> {
    let query = fold(query);
    let query = query.trim();
    let mut found: Vec<(Match, usize)> = apps
        .iter()
        .enumerate()
        .filter_map(|(index, app)| Some((find(&fold(&app.name), query)?, index)))
        .collect();
    found.sort_by_key(|&(quality, _)| quality);
    found.into_iter().map(|(_, index)| index).collect()
}

/// How a name matches, best first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Match {
    Whole,
    Start,
    /// The start of a word: `code` in "Visual Studio Code".
    Word,
    /// `vsc` for "Visual Studio Code".
    Initials,
    Inside,
    /// Every word typed is somewhere in the name, in any order.
    Scattered,
}

/// Both already folded.
fn find(name: &str, query: &str) -> Option<Match> {
    if name == query {
        return Some(Match::Whole);
    }
    if name.starts_with(query) {
        return Some(Match::Start);
    }
    let starts = || {
        let mut previous = ' ';
        name.char_indices().filter(move |&(_, c)| {
            let start = c.is_alphanumeric() && !previous.is_alphanumeric();
            previous = c;
            start
        })
    };
    if starts().any(|(at, _)| name[at..].starts_with(query)) {
        return Some(Match::Word);
    }
    let initials: String = starts().map(|(_, c)| c).collect();
    if initials.starts_with(query) {
        return Some(Match::Initials);
    }
    if name.contains(query) {
        return Some(Match::Inside);
    }
    query
        .split_whitespace()
        .all(|word| name.contains(word))
        .then_some(Match::Scattered)
}

/// Without case nor accents: `parametres` finds "Paramètres".
fn fold(text: &str) -> String {
    let mut folded = String::with_capacity(text.len());
    for c in text.chars().flat_map(char::to_lowercase) {
        match c {
            'à'..='å' => folded.push('a'),
            'æ' => folded.push_str("ae"),
            'ç' => folded.push('c'),
            'è'..='ë' => folded.push('e'),
            'ì'..='ï' => folded.push('i'),
            'ñ' => folded.push('n'),
            'ò'..='ö' => folded.push('o'),
            'œ' => folded.push_str("oe"),
            'ù'..='ü' => folded.push('u'),
            'ý' | 'ÿ' => folded.push('y'),
            // Installers like to write it in names: it reads as a space.
            '\u{a0}' => folded.push(' '),
            c => folded.push(c),
        }
    }
    folded
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found<'a>(names: &[&'a str], query: &str) -> Vec<&'a str> {
        let apps: Vec<App> = names
            .iter()
            .map(|name| App {
                id: name.to_string(),
                name: name.to_string(),
                icon: None,
            })
            .collect();
        search(&apps, query).into_iter().map(|i| names[i]).collect()
    }

    #[test]
    fn an_empty_query_keeps_everything_in_order() {
        assert_eq!(found(&["B", "A"], ""), ["B", "A"]);
        assert_eq!(found(&["B", "A"], "  "), ["B", "A"]);
    }

    #[test]
    fn the_best_matches_come_first() {
        let names = [
            "Barcode",            // inside
            "Code Writer",        // start
            "Codec",              // start, after the previous one
            "Visual Studio Code", // word
            "Code",               // whole
            "Spotify",
        ];
        assert_eq!(
            found(&names, "code"),
            [
                "Code",
                "Code Writer",
                "Codec",
                "Visual Studio Code",
                "Barcode"
            ]
        );
    }

    #[test]
    fn finds_by_initials_and_by_words_in_any_order() {
        let names = ["Visual Studio Code", "Microsoft Edge"];
        assert_eq!(found(&names, "vsc"), ["Visual Studio Code"]);
        assert_eq!(found(&names, "code vis"), ["Visual Studio Code"]);
        assert_eq!(found(&names, "studio code"), ["Visual Studio Code"]);
        assert!(found(&names, "code edge").is_empty());
    }

    #[test]
    fn case_and_accents_do_not_matter() {
        let names = ["Paramètres", "Éditeur"];
        assert_eq!(found(&names, "PARAMETRES"), ["Paramètres"]);
        assert_eq!(found(&names, "éd"), ["Éditeur"]);
        assert_eq!(found(&names, "ed"), ["Éditeur"]);
    }
}
