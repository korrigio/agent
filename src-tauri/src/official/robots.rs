//! What a site allows programs, as it says in its `robots.txt` (RFC 9309).

use std::time::Duration;

/// How the sites can name this app in their rules, in small letters.
const TOKEN: &str = "korrigioagent";

#[derive(Debug, Default, PartialEq)]
pub struct Rules {
    /// The beginning of an address, and whether it is allowed.
    paths: Vec<(String, bool)>,
    /// So long the site wants programs to wait between two requests.
    pub wait: Duration,
}

impl Rules {
    pub fn parse(text: &str) -> Self {
        let (mut own, mut general) = (None, None);
        // The groups for which the next line counts.
        let (mut is_own, mut is_general, mut in_names) = (false, false, false);
        for line in text.trim_start_matches('\u{feff}').lines() {
            let line = line.split('#').next().unwrap_or_default();
            let Some((field, value)) = line.split_once(':') else {
                continue;
            };
            let (field, value) = (field.trim().to_lowercase(), value.trim());
            if field == "user-agent" {
                if !in_names {
                    (is_own, is_general) = (false, false);
                }
                in_names = true;
                is_general |= value == "*";
                // It can also have a version.
                is_own |= value.split('/').next().unwrap_or_default().to_lowercase() == TOKEN;
                if is_own {
                    own.get_or_insert_with(Self::default);
                }
                continue;
            }
            if !matches!(field.as_str(), "allow" | "disallow" | "crawl-delay") {
                continue;
            }
            in_names = false;
            let own = own.as_mut().filter(|_| is_own);
            let general = is_general.then(|| general.get_or_insert_with(Self::default));
            for rules in own.into_iter().chain(general) {
                rules.take(&field, value);
            }
        }
        own.or(general).unwrap_or_default()
    }

    fn take(&mut self, field: &str, value: &str) {
        if field != "crawl-delay" {
            // An empty rule forbids nothing.
            if !value.is_empty() {
                self.paths.push((value.into(), field == "allow"));
            }
        } else if let Ok(seconds) = value.parse::<f32>()
            && let Ok(wait) = Duration::try_from_secs_f32(seconds)
        {
            self.wait = self.wait.max(wait);
        }
    }

    /// The longest rule that fits decides. `path` includes what stands behind a question mark.
    pub fn allows(&self, path: &str) -> bool {
        let fitting = self.paths.iter().filter(|(rule, _)| fits(rule, path));
        let best = fitting.max_by_key(|(rule, is_allowed)| (rule.len(), *is_allowed));
        best.is_none_or(|(_, is_allowed)| *is_allowed)
    }
}

/// `*` stands for anything, and `$` at the end for the end.
fn fits(rule: &str, path: &str) -> bool {
    let (rule, is_whole) = match rule.strip_suffix('$') {
        Some(rule) => (rule, true),
        None => (rule, false),
    };
    let mut parts = rule.split('*');
    let Some(mut rest) = path.strip_prefix(parts.next().unwrap_or_default()) else {
        return false;
    };
    let mut parts = parts.peekable();
    if parts.peek().is_none() {
        return !is_whole || rest.is_empty();
    }
    while let Some(part) = parts.next() {
        if is_whole && parts.peek().is_none() {
            return rest.ends_with(part);
        }
        let Some(position) = rest.find(part) else {
            return false;
        };
        rest = &rest[position + part.len()..];
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_longest_rule_decides() {
        let rules = Rules::parse(
            "User-agent: *\nDisallow: /\nAllow: /plan/\nDisallow: /plan/geheim # nicht\nDisallow: /*.zip$\nAllow: /plan/*.pdf",
        );
        for (path, is_allowed) in [
            ("/", false),
            ("/plan/", true),
            ("/plan/geheim/a", false),
            ("/plan/geheim/a.pdf", false),
            ("/plan/a.zip", false),
            ("/plan/a.zip?b", true),
            ("/anderes", false),
        ] {
            assert_eq!(rules.allows(path), is_allowed, "{path}");
        }
        let same = Rules::parse("User-agent: *\nDisallow: /a\nAllow: /a");
        assert!(same.allows("/a"));
    }

    #[test]
    fn a_group_for_this_app_replaces_the_general_one() {
        let text = "User-agent: Andere\nUser-agent: KorrigioAgent/1\nCrawl-delay: 2.5\nDisallow: /a\n\nUser-agent: *\nDisallow: /";
        let rules = Rules::parse(text);
        assert!(rules.allows("/b") && !rules.allows("/a"));
        assert_eq!(rules.wait, Duration::from_millis(2500));
        // An own group without a rule allows everything.
        let empty =
            Rules::parse("User-agent: KorrigioAgent\nDisallow:\n\nUser-agent: *\nDisallow: /");
        assert!(empty.allows("/a"));
        // The groups of others count for nobody else.
        let others = Rules::parse("User-agent: Andere\nDisallow: /\nCrawl-delay: 9");
        assert_eq!(others, Rules::default());
    }

    #[test]
    fn what_nobody_understands_is_left_out() {
        let rules = Rules::parse(
            "\u{feff}user-agent:*\nCrawl-delay: bald\nCrawl-delay: -3\nQuatsch\nSitemap: https://a.test/\nDISALLOW:/a",
        );
        assert_eq!(rules.wait, Duration::ZERO);
        assert!(!rules.allows("/a") && rules.allows("/b"));
    }
}
