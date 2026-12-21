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
    pub match_any: bool,
    pub url_contains: Option<String>,
    pub title_scoped: bool,
    had_text: bool,
}
impl Query {
    /// Browse only with at least one real metadata filter, not a blank or exclusion-only query.
    pub fn filter_only(&self) -> bool {
        self.expression.is_empty()
            && !self.had_text
            && (self.site.is_some()
                || self.filetype.is_some()
                || self.after.is_some()
                || self.before.is_some()
                || self.past_seconds.is_some()
                || self.url_contains.is_some())
    }
    pub fn web_only(&self) -> bool {
        self.title_scoped || self.url_contains.is_some()
    }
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
    if b.len() != 10
        || b[4] != b'-'
        || b[7] != b'-'
        || !b
            .iter()
            .enumerate()
            .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit())
    {
        return false;
    }
    let year = s[..4].parse::<u16>().unwrap_or(0);
    let month = s[5..7].parse::<u8>().unwrap_or(0);
    let day = s[8..].parse::<u8>().unwrap_or(0);
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => 0,
    };
    year > 0 && day > 0 && day <= days
}
pub fn parse(input: &str) -> Query {
    let mut q = Query::default();
    let bounded: String = input.chars().take(512).collect();
    let input = bounded.as_str();
    let lower = input.to_ascii_lowercase();
    let input = ["what is ", "who is ", "define:"]
        .iter()
        .find(|prefix| lower.starts_with(**prefix))
        .map(|prefix| &input[prefix.len()..])
        .unwrap_or(input);
    let mut chars = input.chars().peekable();
    let (mut positives, mut negatives) = (Vec::new(), Vec::new());
    let mut prefixes = 0;
    let mut invalid = false;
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
        let title = chars
            .clone()
            .take(8)
            .collect::<String>()
            .eq_ignore_ascii_case("intitle:");
        if title {
            for _ in 0..8 {
                chars.next();
            }
            q.title_scoped = true;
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
        if !excluded && !phrase && !title {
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
                        } else {
                            invalid = true;
                        }
                        continue;
                    }
                    "before" => {
                        if date(value) {
                            q.before = Some(value.into());
                        } else {
                            invalid = true;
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
                    "match" => {
                        q.match_any = value.eq_ignore_ascii_case("any");
                        continue;
                    }
                    "inurl" => {
                        if !value.is_empty()
                            && value.len() <= 128
                            && value.chars().all(|c| !c.is_control())
                        {
                            q.url_contains = Some(value.to_ascii_lowercase());
                        }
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
        q.had_text = true;
        let prefix = if !phrase {
            part.strip_suffix('*')
        } else {
            None
        };
        if let Some(prefix) = prefix {
            prefixes += 1;
            if prefixes > 3
                || !(3..=64).contains(&prefix.chars().count())
                || !prefix.chars().all(char::is_alphanumeric)
            {
                invalid = true;
                continue;
            }
        }
        if let Some(mut term) = quoted(
            &prefix
                .unwrap_or(&part)
                .chars()
                .take(128)
                .collect::<String>(),
        ) {
            if prefix.is_some() {
                term.push('*');
            }
            if title {
                term = format!("title : {term}");
            }
            if excluded {
                negatives.push(term);
            } else {
                positives.push((
                    term,
                    if !phrase && !required && !title && prefix.is_none() {
                        Some(part.to_ascii_lowercase())
                    } else {
                        None
                    },
                    required || title,
                ));
            }
        }
    }
    if invalid
        || q.after
            .as_ref()
            .zip(q.before.as_ref())
            .is_some_and(|(a, b)| a >= b)
    {
        q.had_text = true;
        return q;
    }
    if !positives.is_empty() {
        let mut mandatory = Vec::new();
        let mut optional = Vec::new();
        for (term, word, required) in positives {
            let term = if q.expand {
                word.as_deref()
                    .and_then(synonym)
                    .map(|synonym| format!("({term} OR \"{synonym}\")"))
                    .unwrap_or(term)
            } else {
                term
            };
            if required || !q.match_any {
                mandatory.push(term);
            } else {
                optional.push(term);
            }
        }
        if !optional.is_empty() {
            mandatory.push(format!("({})", optional.join(" OR ")));
        }
        q.expression = mandatory.join(" AND ");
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
/// Bounded optimal-string-alignment distance (adjacent transposition costs one).
/// Corpus candidates are already length-limited; no per-candidate heap allocation.
pub fn typo_distance(a: &str, b: &str, max: u8) -> Option<u8> {
    const CAP: usize = 34;
    fn scalars(s: &str) -> Option<([char; CAP], usize)> {
        let mut buf = ['\0'; CAP];
        let mut n = 0;
        for c in s.chars() {
            *buf.get_mut(n)? = c;
            n += 1;
        }
        Some((buf, n))
    }
    let (a, m) = scalars(a)?;
    let (b, n) = scalars(b)?;
    if m.abs_diff(n) > usize::from(max) {
        return None;
    }
    let mut prior = [0u8; CAP + 1];
    let mut previous = [0u8; CAP + 1];
    let mut row = [0u8; CAP + 1];
    for j in 0..=n {
        previous[j] = j as u8;
    }
    for i in 1..=m {
        row[0] = i as u8;
        for j in 1..=n {
            row[j] = (previous[j] + 1)
                .min(row[j - 1] + 1)
                .min(previous[j - 1] + u8::from(a[i - 1] != b[j - 1]));
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                row[j] = row[j].min(prior[j - 2] + 1);
            }
        }
        std::mem::swap(&mut prior, &mut previous);
        std::mem::swap(&mut previous, &mut row);
    }
    (previous[n] <= max).then_some(previous[n])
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
        assert_eq!(
            parse("rust* guide -java*").expression,
            r#""rust"* AND "guide" NOT "java"*"#
        );
        assert!(parse("r* site:example.org").expression.is_empty());
        assert!(!parse("r* site:example.org").filter_only());
        assert!(!parse("site:example.org after:2025-02-29").filter_only());
        assert!(parse("after:2024-02-29").filter_only());
        assert!(!parse("after:2025-01-01 before:2024-01-01").filter_only());
        assert_eq!(edit_distance("rust", "rsut"), 2);
        assert_eq!(edit_distance("search", "serch"), 1);
        assert_eq!(typo_distance("rsut", "rust", 1), Some(1));
        assert_eq!(typo_distance("ustr", "rust", 1), None);
        assert_eq!(typo_distance("école", "écloe", 1), Some(1));
        assert_eq!(typo_distance("x", &"a".repeat(35), 2), None);
        assert!(parse("site:example.org").filter_only());
        assert!(!parse("site:example.org -foo").filter_only());
        assert!(!parse("site:example.org ***").filter_only());
        assert!(!parse("sort:recent").filter_only());
        assert_eq!(
            parse(r#"intitle:"memory safety" rust inurl:guide"#).expression,
            r#"title : "memory safety" AND "rust""#
        );
        assert_eq!(
            parse("rust c +guide -java match:any").expression,
            r#""guide" AND ("rust" OR "c") NOT "java""#
        );
    }
}
