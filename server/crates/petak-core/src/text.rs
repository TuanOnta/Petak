//! Names as people read, write, and search for them.

/// The same change that the database makes to a name before it searches in it.
pub fn search_form(name: &str) -> String {
    name.chars().map(|c| if matches!(c, '-' | '_' | '.' | '/') { ' ' } else { c }).collect::<String>().to_lowercase()
}

/// What someone typed, as separate words.
pub fn search_words(typed: &str) -> Vec<String> {
    search_form(typed).split_whitespace().map(str::to_owned).collect()
}

/// Whether a text matches a pattern. `*` matches anything, and nothing else is special.
pub fn matches(pattern: &str, text: &str) -> bool {
    let (pattern, text) = (pattern.trim().to_lowercase(), text.to_lowercase());
    let mut parts = pattern.split('*');
    let first = parts.next().unwrap_or_default();
    let Some(mut left) = text.strip_prefix(first) else { return false };
    let Some(last) = parts.next_back() else { return left.is_empty() };
    for part in parts {
        let Some((_, after)) = left.split_once(part) else { return false };
        left = after;
    }
    left.ends_with(last)
}

/// "service" becomes "services", and "proxy" becomes "proxies". "Metrics" is already more than one.
pub fn plural(word: &str) -> String {
    if let Some((word, rest)) = word.split_once(" (") {
        return format!("{} ({rest}", plural(word));
    }
    let lower = word.to_lowercase();
    if lower.ends_with('s') && !["ss", "us", "is"].iter().any(|end| lower.ends_with(end)) {
        return word.to_owned();
    }
    let before_y = lower.strip_suffix('y').and_then(|rest| rest.chars().next_back());
    if let (Some(letter), Some(stem)) = (before_y, word.strip_suffix('y'))
        && !"aeiou".contains(letter)
    {
        format!("{stem}ies")
    } else if ["s", "x", "z", "ch", "sh"].iter().any(|end| lower.ends_with(end)) {
        format!("{word}es")
    } else {
        format!("{word}s")
    }
}

/// The name of a type inside a sentence: "Load balancer" becomes "load balancer". "DNS zone", "StatefulSet", and
/// "Kubernetes service" stay as they are.
pub fn inside_sentence(name: &str) -> String {
    let word = name.split(' ').next().unwrap_or_default();
    let proper = word == "Kubernetes" || word.chars().skip(1).any(char::is_uppercase);
    let mut letters = name.chars();
    match letters.next() {
        Some(first) if !proper => first.to_lowercase().chain(letters).collect(),
        Some(_) | None => name.to_owned(),
    }
}

/// "12 services", or "1 service".
pub fn count(number: u64, one: &str) -> String {
    if number == 1 { format!("1 {one}") } else { format!("{} {}", thousands(number), plural(one)) }
}

/// 12480 becomes "12,480".
pub fn thousands(number: u64) -> String {
    let digits = number.to_string();
    let mut text = String::with_capacity(digits.len() + digits.len() / 3);
    for (place, digit) in digits.chars().enumerate() {
        if place > 0 && (digits.len() - place).is_multiple_of(3) {
            text.push(',');
        }
        text.push(digit);
    }
    text
}

/// "a", "a and b", or "a, b, and c".
pub fn listed(names: &[&str]) -> String {
    match names {
        [] => String::new(),
        [one] => (*one).to_owned(),
        [one, two] => format!("{one} and {two}"),
        [some @ .., last] => format!("{}, and {last}", some.join(", ")),
    }
}

/// "a, b, and 4 more".
pub fn few(names: &[&str], most: usize) -> String {
    match names.get(..most) {
        Some(some) if names.len() > most + 1 => {
            format!("{}, and {} more", some.join(", "), thousands((names.len() - most) as u64))
        }
        Some(_) | None => listed(names),
    }
}

/// "a server", "an Ingress", or "an HTTPRoute".
pub fn article(thing: &str) -> String {
    let mut letters = thing.chars();
    let (first, second) = (letters.next().unwrap_or_default(), letters.next().unwrap_or_default());
    // These letters are spoken like "aitch".
    let is_spelled = first.is_uppercase() && second.is_uppercase() && "FHLMNRSX".contains(first);
    let an = is_spelled || "aeiou".contains(first.to_ascii_lowercase());
    format!("{} {thing}", if an { "an" } else { "a" })
}

/// "a", "a or b", or "a, b, or c".
pub fn one_of(names: &[&str]) -> String {
    match names {
        [some @ .., last] if !some.is_empty() => {
            format!("{}{} or {last}", some.join(", "), if some.len() > 1 { "," } else { "" })
        }
        _ => listed(names),
    }
}

/// A team name made from a namespace or a label: "internal-tools" becomes "Internal tools".
pub fn title(text: &str) -> String {
    let words = text.replace(['-', '_', '.'], " ");
    let mut letters = words.trim().chars();
    letters.next().map(|first| first.to_uppercase().chain(letters).collect()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patterns() {
        for (pattern, text, fits) in [
            ("payment-*", "payment-prod", true),
            ("payment-*", "Payment-Prod", true),
            ("payment-*", "payments", false),
            ("payment", "payment", true),
            ("payment", "payment-prod", false),
            ("*", "", true),
            ("*", "anything", true),
            ("a*b*c", "a-x-b-y-c", true),
            ("a*b*c", "acb", false),
            ("*-db", "orders-db", true),
            ("*db*", "my-db-1", true),
            ("a*a", "a", false),
            ("a*a", "aa", true),
            ("pay?ent", "payment", false),
            ("pay.*", "payment", false),
            ("", "", true),
            ("", "x", false),
        ] {
            assert_eq!(matches(pattern, text), fits, "{pattern} {text}");
        }
    }

    #[test]
    fn search_ignores_the_separators_people_mix_up() {
        assert_eq!(search_words("legacy fraud VM"), search_words("legacy-fraud-vm"));
        assert_eq!(search_words("  a__b..c//d "), ["a", "b", "c", "d"]);
    }

    #[test]
    fn words_for_people() {
        assert_eq!(count(1, "service"), "1 service");
        assert_eq!(count(1200, "proxy"), "1,200 proxies");
        assert_eq!(count(2, "ingress"), "2 ingresses");
        assert_eq!(count(2, "gateway"), "2 gateways");
        assert_eq!(count(3, "cache"), "3 caches");
        assert_eq!(count(4, "switch"), "4 switches");
        assert_eq!(count(2, "metrics"), "2 metrics");
        assert_eq!(count(2, "virtual network (VPC)"), "2 virtual networks (VPC)");
        assert_eq!(thousands(1_234_567), "1,234,567");
        assert_eq!(thousands(999), "999");
        assert_eq!(inside_sentence("Load balancer"), "load balancer");
        for name in ["DNS zone", "StatefulSet", "CronJob", "Kubernetes service", "IoT sensor", ""] {
            assert_eq!(inside_sentence(name), name);
        }
        assert_eq!(title("internal-tools"), "Internal tools");
        assert_eq!(listed(&["a", "b", "c"]), "a, b, and c");
        assert_eq!(few(&["a", "b", "c", "d"], 2), "a, b, and 2 more");
        assert_eq!(few(&["a", "b", "c"], 2), "a, b, and c");
        assert_eq!(
            ["server", "Ingress", "HTTPRoute", "DNS zone"].map(article),
            ["a server", "an Ingress", "an HTTPRoute", "a DNS zone"]
        );
        assert_eq!([one_of(&["a"]), one_of(&["a", "b"]), one_of(&["a", "b", "c"])], ["a", "a or b", "a, b, or c"]);
    }
}
