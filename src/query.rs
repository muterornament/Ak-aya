//! Safe compilation of user queries to FTS5 expressions.
#[derive(Debug, Default)]
pub struct Query {
    pub expression: String,
    pub site: Option<String>,
    pub filetype: Option<String>,
    pub after: Option<String>,
    pub before: Option<String>,
    pub past_seconds: Option<i64>,
    pub recent: bool,
    pub show_duplicates: bool,
    pub expand: bool,
}

fn quoted(s: &str) -> Option<String> {
    let trimmed = s.trim();
    if trimmed.is_empty() || !trimmed.chars().any(char::is_alphanumeric) {
        return None;
    }
    // Binding the query as a parameter is necessary but not sufficient: escape FTS syntax too.
    Some(format!("\"{}\"", trimmed.replace('"', "\"\"")))
}
fn date(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 10
        && b[4] == b'-'
        && b[7] == b'-'
        && b.iter()
            .enumerate()
            .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit())
        && (1..=12).contains(&s[5..7].parse::<u8>().unwrap_or(0))
        && (1..=31).contains(&s[8..10].parse::<u8>().unwrap_or(0))
}
pub fn parse(input: &str) -> Query {
    let mut q = Query::default();
    let lower = input.to_ascii_lowercase();
    let input = ["what is ", "who is ", "define:"]
        .iter()
        .find(|prefix| lower.starts_with(**prefix))
        .map(|prefix| &input[prefix.len()..])
        .unwrap_or(input);
    let bounded: String = input.chars().take(512).collect();
    let mut chars = bounded.chars().peekable();
    let (mut positives, mut negatives) = (Vec::new(), Vec::new());
    for _ in 0..24 {
        while chars.peek().is_some_and(|c| c.is_whitespace()) {
            chars.next();
        }
        let Some(&first) = chars.peek() else {
            break;
        };
        let excluded = first == '-';
        let required = first == '+';
        if excluded || first == '+' {
            chars.next();
        }
        let phrase = chars.peek() == Some(&'"');
        let mut part = String::new();
        if phrase {
            chars.next();
            for c in chars.by_ref() {
                if c == '"' {
                    break;
                }
                part.push(c);
            }
        } else {
            while chars.peek().is_some_and(|c| !c.is_whitespace()) {
                part.push(chars.next().unwrap());
            }
        }
        if !excluded && !phrase {
            if let Some((key, value)) = part.split_once(':') {
                match key.to_ascii_lowercase().as_str() {
                    "site" => {
                        let h = value.trim_matches('.').to_ascii_lowercase();
                        if !h.is_empty()
                            && h.len() <= 253
                            && h.chars()
                                .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
                        {
                            q.site = Some(h);
                        }
                        continue;
                    }
                    "filetype" => {
                        let v = value.to_ascii_lowercase();
                        if !v.is_empty()
                            && v.len() <= 12
                            && v.chars().all(|c| c.is_ascii_alphanumeric())
                        {
                            q.filetype = Some(v);
                        }
                        continue;
                    }
                    "after" => {
                        if date(value) {
                            q.after = Some(value.into());
                        }
                        continue;
                    }
                    "before" => {
                        if date(value) {
                            q.before = Some(value.into());
                        }
                        continue;
                    }
                    "sort" => {
                        q.recent = value == "recent";
                        continue;
                    }
                    "duplicates" => {
                        q.show_duplicates = value == "show";
                        continue;
                    }
                    "expand" => {
                        q.expand = value == "on";
                        continue;
                    }
                    "past" => {
                        q.past_seconds = match value {
                            "hour" => Some(3600),
                            "day" => Some(86400),
                            "week" => Some(604800),
                            "month" => Some(2592000),
                            "year" => Some(31536000),
                            _ => None,
                        };
                        continue;
                    }
                    _ => {}
                }
            }
        }
        if let Some(term) = quoted(&part.chars().take(128).collect::<String>()) {
            if excluded {
                negatives.push(term);
            } else {
                positives.push((
                    term,
                    if !phrase && !required {
                        Some(part.to_ascii_lowercase())
                    } else {
                        None
                    },
                ));
            }
        }
    }
    if !positives.is_empty() {
        let clauses: Vec<_> = positives
            .into_iter()
            .map(|(term, word)| {
                if q.expand {
                    if let Some(synonym) = word.as_deref().and_then(synonym) {
                        return format!("({term} OR \"{synonym}\")");
                    }
                }
                term
            })
            .collect();
        q.expression = clauses.join(" AND ");
        for term in negatives {
            q.expression.push_str(" NOT ");
            q.expression.push_str(&term);
        }
    }
    q
}

fn synonym(word: &str) -> Option<&'static str> {
    Some(match word {
        "laptop" => "notebook",
        "notebook" => "laptop",
        "cheap" => "affordable",
        "affordable" => "cheap",
        "car" => "automobile",
        "automobile" => "car",
        "movie" => "film",
        "film" => "movie",
        "phone" => "smartphone",
        "smartphone" => "phone",
        _ => return None,
    })
}

/// Unicode scalar Levenshtein distance, O(min(m,n)) working memory.
pub fn edit_distance(a: &str, b: &str) -> usize {
    let a: Vec<_> = a.chars().collect();
    let b: Vec<_> = b.chars().collect();
    let (a, b) = if a.len() < b.len() { (b, a) } else { (a, b) };
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.iter().enumerate() {
        let mut prev = row[0];
        row[0] = i + 1;
        for (j, y) in b.iter().enumerate() {
            let old = row[j + 1];
            row[j + 1] = (row[j] + 1).min(old + 1).min(prev + usize::from(x != y));
            prev = old;
        }
    }
    row[b.len()]
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn query_operators() {
        let q=parse("\"memory safety\" +rust -java site:Example.org filetype:pdf after:2025-01-01 past:week");
        assert_eq!(q.expression, "\"memory safety\" AND \"rust\" NOT \"java\"");
        assert_eq!(q.site.as_deref(), Some("example.org"));
        assert_eq!(q.filetype.as_deref(), Some("pdf"));
        assert_eq!(q.past_seconds, Some(604800));
        assert!(parse("-rust").expression.is_empty());
        assert_eq!(parse("தமிழ்").expression, "\"தமிழ்\"");
        assert_eq!(edit_distance("rust", "rsut"), 2);
        assert_eq!(edit_distance("search", "serch"), 1);
    }
}
