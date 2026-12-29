//! What filter lists say about whole pages that the `adblock` crate does not know: ads that open as a page of their own
//! (`$popup`), and links that lead to their goal only by way of a tracker, with the goal in the address (`$urlskip`).
//!
//! [`Sorter`] takes those out of the lists, and turns them into rules the crate does know: two small sets of their own, for
//! requests of the type "document". The rest it hands back, with the options for which the crate would drop a whole rule
//! said in its own words.

use adblock::Engine;
use adblock::lists::{FilterSet, ParseOptions};
use adblock::request::Request;
use base64::Engine as _;
use std::collections::HashMap;

/// What a rule can be for, as options of it.
const KINDS: [&str; 26] = [
    "all", "beacon", "css", "doc", "document", "font", "frame", "image", "inline-font", "inline-script", "media", "object", "object-subrequest", "other", "ping",
    "popunder", "popup", "script", "stylesheet", "subdocument", "websocket", "xhr", "xmlhttprequest", "webrtc", "genericblock", "elemhide",
];
/// With one of these a rule does something else than block.
const CHANGES: [&str; 13] =
    ["csp", "removeparam", "redirect", "redirect-rule", "rewrite", "replace", "uritransform", "permissions", "reason", "urlskip", "generichide", "ghide", "cname"];

/// Who a list is from.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Source {
    /// It may use all scripts, and send links elsewhere.
    pub trusted: bool,
    /// The servers it names are harmful: pages there are not to be opened, either.
    pub harmful: bool,
}

#[derive(Default)]
pub struct Sorter {
    popups: String,
    detours: String,
    steps: HashMap<String, Vec<Step>>,
}

pub struct Pages {
    popups: Engine,
    detours: Engine,
    /// By the rule in `detours`.
    steps: HashMap<String, Vec<Step>>,
}

impl Sorter {
    /// Notes what this list says about pages; the rest of it is returned.
    pub fn sort(&mut self, text: &str, from: Source) -> String {
        let mut rest = String::with_capacity(text.len());
        for line in text.lines() {
            // A rule for all kinds of requests is not for pages, unless it says so.
            if from.harmful && line.starts_with("||") && line.ends_with('^') {
                add(&mut rest, &[line, "$document"]);
            }
            match self.rule(line, from) {
                Some(changed) => add(&mut rest, &[&changed]),
                None => add(&mut rest, &[line]),
            }
        }
        rest
    }

    /// `None`: it stays as it is.
    fn rule(&mut self, line: &str, from: Source) -> Option<String> {
        // Most lines hide something, or have no options.
        if line.starts_with('!') || !line.contains('$') || ["##", "#@", "#?", "#$"].iter().any(|s| line.contains(s)) {
            return None;
        }
        let skip = line.find("urlskip");
        let dollar = line[..skip.unwrap_or(line.len())].rfind('$')?;
        let (pattern, options) = (&line[..dollar], &line[dollar + 1..]);
        if let Some(skip) = skip {
            let exception = line.starts_with("@@");
            if from.trusted
                && let Some((steps, after)) = line[skip..].strip_prefix("urlskip=").map(steps).unwrap_or_else(|| exception.then(|| (vec![], &line[skip + "urlskip".len()..])))
            {
                let others = [&line[dollar + 1..skip], after].concat();
                let rule = for_pages(pattern, &others.split(',').filter(|o| !o.is_empty()).collect::<Vec<_>>());
                add(&mut self.detours, &[&rule]);
                self.steps.insert(rule, steps);
            }
            return Some(String::new());
        }
        let options: Vec<&str> = options.split(',').collect();
        let has = |names: &[&str]| options.iter().any(|o| names.contains(&o.split('=').next().unwrap_or_default()));
        if has(&["popup", "all"]) && !has(&CHANGES) {
            add(&mut self.popups, &[&for_pages(pattern, &options)]);
        }
        let pop = has(&["popup", "popunder"]);
        // What a page may load is said of pages anyway.
        let limits = has(&["csp"]) && has(&["doc", "document"]);
        if !pop && !limits && !has(&["denyallow", "ehide"]) {
            return None;
        }
        // Without its last kind it would be for all of them.
        if pop && !options.iter().any(|o| KINDS.contains(&o.trim_start_matches('~')) && !["popup", "popunder"].contains(o)) {
            return Some(String::new());
        }
        // "Everywhere but at" is "to, but not to".
        let mut to: Vec<String> = vec![];
        let mut kept: Vec<&str> = vec![];
        for option in options {
            match option.split_once('=') {
                Some(("to", hosts)) => to.extend(hosts.split('|').map(str::to_owned)),
                Some(("denyallow", hosts)) => to.extend(hosts.split('|').map(|h| format!("~{h}"))),
                _ if ["popup", "popunder"].contains(&option) || limits && ["doc", "document"].contains(&option) => {}
                _ if option == "ehide" => kept.push("ghide"),
                _ => kept.push(option),
            }
        }
        let to = (!to.is_empty()).then(|| format!("to={}", to.join("|")));
        kept.extend(to.as_deref());
        Some(format!("{pattern}${}", kept.join(",")))
    }

    pub fn done(self) -> Pages {
        // The rule that matched has to be known only for the links.
        let engine = |text: String, which: bool| {
            let mut set = FilterSet::new(which);
            set.add_filter_list(text, ParseOptions::default());
            Engine::new_with_filter_set(set)
        };
        Pages { popups: engine(self.popups, false), detours: engine(self.detours, true), steps: self.steps }
    }
}

fn add(to: &mut String, parts: &[&str]) {
    if parts.iter().any(|p| !p.is_empty()) {
        parts.iter().for_each(|p| to.push_str(p));
        to.push('\n');
    }
}

/// The rule, for pages instead of what it was for.
fn for_pages(pattern: &str, options: &[&str]) -> String {
    let kept = options.iter().filter(|o| !KINDS.contains(&o.trim_start_matches('~')));
    std::iter::once(&"document").chain(kept).fold(format!("{pattern}$"), |rule, o| if rule.ends_with('$') { rule + o } else { rule + "," + o })
}

impl Pages {
    /// Whether the page `url`, which one at `from` opens in a new tab or window, is an ad.
    pub fn popup(&self, url: &str, from: &str) -> bool {
        Request::new(url, from, "document", "GET").is_ok_and(|r| self.popups.check_network_request(&r).should_block())
    }

    /// Where the page `url` only leads on to. `barred`: it is not to be opened itself, which few rules pass over.
    pub fn goal(&self, url: &str, barred: bool) -> Option<String> {
        let request = Request::new(url, url, "document", "GET").ok()?;
        let result = self.detours.check_network_request(&request);
        let steps = self.steps.get(&result.filter.filter(|_| result.exception.is_none())?.raw_line?)?;
        if barred && !steps.contains(&Step::Blocked) {
            return None;
        }
        follow(url, steps)
    }
}

// ---------------------------------------------------------------- links with a detour

/// How to get from an address to the one in it, step by step.
#[derive(Debug, Clone, PartialEq)]
enum Step {
    /// `?name`: what this parameter says.
    Parameter(String),
    /// `&2`: the name of the second parameter.
    Name(usize),
    /// `#`: what is after it.
    Hash,
    /// `/.../`: what is in its first brackets.
    Find(String),
    /// `+https`
    Https,
    /// `-base64`, `-safebase64`
    Base64,
    /// `-uricomponent`
    Percent,
    /// `-blocked`: also if the address itself is not to be opened.
    Blocked,
}

/// The steps at the beginning of `text`, and what follows them: more options, after a comma. An expression may have
/// commas and spaces of its own.
fn steps(text: &str) -> Option<(Vec<Step>, &str)> {
    let (mut found, mut rest) = (vec![], text);
    loop {
        let end = match rest.strip_prefix('/') {
            Some(inner) => {
                let mut escaped = false;
                1 + inner.char_indices().find(|(_, c)| if escaped { escaped = false; false } else { escaped = *c == '\\'; *c == '/' })?.0 + 1
            }
            None => rest.find([' ', ',']).unwrap_or(rest.len()),
        };
        let (word, after) = rest.split_at(end);
        found.push(match word {
            "#" => Step::Hash,
            "+https" => Step::Https,
            "-base64" | "-safebase64" => Step::Base64,
            "-uricomponent" => Step::Percent,
            "-blocked" => Step::Blocked,
            _ if word.starts_with('/') => Step::Find(word[1..word.len() - 1].to_owned()),
            _ => match (word.strip_prefix('?'), word.strip_prefix('&')) {
                (Some(name), _) => Step::Parameter(name.to_owned()),
                (_, Some(place)) => Step::Name(place.parse::<usize>().ok()?.checked_sub(1)?),
                _ => return None,
            },
        });
        match after.strip_prefix(' ') {
            Some(more) => rest = more,
            None => return Some((found, after)),
        }
    }
}

fn follow(url: &str, steps: &[Step]) -> Option<String> {
    let mut now = url.to_owned();
    for step in steps {
        now = match step {
            Step::Parameter(name) => url::Url::parse(&now).ok()?.query_pairs().find(|(n, _)| n == name)?.1.replace(' ', "%20"),
            Step::Name(place) => url::Url::parse(&now).ok()?.query_pairs().nth(*place)?.0.into_owned(),
            Step::Hash => now.split_once('#')?.1.to_owned(),
            Step::Find(expression) => regex::Regex::new(expression).ok()?.captures(&now)?.get(1)?.as_str().to_owned(),
            Step::Https => format!("https://{}", now.trim_start_matches("https://").trim_start_matches("http://")),
            Step::Base64 => {
                let plain: String = now.trim_end_matches('=').chars().map(|c| match c { '-' => '+', '_' => '/', c => c }).collect();
                String::from_utf8(base64::engine::general_purpose::STANDARD_NO_PAD.decode(plain).ok()?).ok()?
            }
            Step::Percent => percent(&now)?,
            Step::Blocked => now,
        };
    }
    // Never to anything but another page, and not in a circle.
    let goal = url::Url::parse(&now).ok()?;
    (matches!(goal.scheme(), "http" | "https") && goal.has_host() && now != url).then_some(now)
}

/// `%2F` is `/`.
fn percent(text: &str) -> Option<String> {
    let (mut bytes, mut rest) = (vec![], text.as_bytes());
    while let [first, after @ ..] = rest {
        if *first == b'%' {
            let digits = std::str::from_utf8(after.get(..2)?).ok()?;
            bytes.push(u8::from_str_radix(digits, 16).ok()?);
            rest = &after[2..];
        } else {
            bytes.push(*first);
            rest = after;
        }
    }
    String::from_utf8(bytes).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    const TRUSTED: Source = Source { trusted: true, harmful: false };

    fn sorted(text: &str, from: Source) -> (Pages, Vec<String>) {
        let mut sorter = Sorter::default();
        let rest = sorter.sort(text, from);
        (sorter.done(), rest.lines().map(str::to_owned).collect())
    }

    #[test]
    fn leaves_other_rules_alone() {
        let text = "! $popup\n||a.test^\n||a.test^$script,domain=b.test\na.test##.x[href$=\"popup\"]\n/x$/$image\n||a.test^$csp=script-src 'self'\n@@||a.test^$ghide\n||a.test^$third-party,removeparam=x";
        let (pages, rest) = sorted(text, TRUSTED);
        assert_eq!(rest, text.lines().collect::<Vec<_>>());
        assert!(!pages.popup("https://a.test/", "https://b.test/"));
    }

    #[test]
    fn knows_ads_in_new_tabs() {
        let text = "||ads.test^$popup\n||both.test^$popup,script,third-party\n@@||ads.test/fine^$popup\n||only.test^$popup,domain=video.test\n||under.test^$popunder\n/^https:\\/\\/[a-z]{5}\\.click\\//$popup";
        let (pages, rest) = sorted(text, Source::default());
        assert_eq!(rest, ["||both.test^$script,third-party"]);
        let news = "https://news.test/a";
        assert!(pages.popup("https://www.ads.test/x", news));
        assert!(!pages.popup("https://ads.test/fine/", news));
        assert!(pages.popup("https://both.test/", news));
        assert!(!pages.popup("https://both.test/", "https://www.both.test/"));
        assert!(!pages.popup("https://only.test/", news));
        assert!(pages.popup("https://only.test/", "https://video.test/watch"));
        assert!(pages.popup("https://abcde.click/?1", news));
    }

    #[test]
    fn limits_are_for_pages_anyway() {
        let (_, rest) = sorted("*$doc,csp=script-src-attr 'none',to=a.test|b.test\n||c.test^$csp=worker-src 'none',document", TRUSTED);
        assert_eq!(rest, ["*$csp=script-src-attr 'none',to=a.test|b.test", "||c.test^$csp=worker-src 'none'"]);
    }

    #[test]
    fn harmful_servers_have_no_pages_either() {
        let list = "! x\n||virus.test^\n||1.2.3.4^\n||part.test/x\n||bad.test^$all";
        let (pages, rest) = sorted(list, Source { trusted: false, harmful: true });
        assert_eq!(rest, ["! x", "||virus.test^$document", "||virus.test^", "||1.2.3.4^$document", "||1.2.3.4^", "||part.test/x", "||bad.test^$all"]);
        assert!(pages.popup("https://bad.test/", "https://news.test/"));
        assert_eq!(sorted(list, TRUSTED).1.len(), 5);
    }

    #[test]
    fn says_everywhere_but_there_in_other_words() {
        let (_, rest) = sorted("*$script,3p,denyallow=a.test|b.test,domain=site.test\n*$xhr,to=com,denyallow=c.com\n@@||site.test^$ehide", Source::default());
        assert_eq!(rest, ["*$script,3p,domain=site.test,to=~a.test|~b.test", "*$xhr,to=com|~c.com", "@@||site.test^$ghide"]);
        let mut set = FilterSet::new(false);
        set.add_filter_list(rest.join("\n"), ParseOptions::default());
        let engine = Engine::new_with_filter_set(set);
        let goes = |url: &str| !engine.check_network_request(&Request::new(url, "https://site.test/", "script", "GET").unwrap()).should_block();
        assert!(goes("https://a.test/x.js") && goes("https://cdn.b.test/x.js") && goes("https://site.test/x.js"));
        assert!(!goes("https://ads.test/x.js"));
    }

    #[test]
    fn goes_straight_to_the_goal() {
        let text = [
            "||go.test/?target=http$doc,urlskip=?target",
            "||mail.test/CL0/$urlskip=/\\/CL0\\/(http.*?)\\/\\d\\/[a-f0-9-]+\\// -uricomponent",
            "||short.test/*/$doc,to=a.short.test|b.short.test,urlskip=/\\.short\\.test\\/[23][mst]{0,2}\\/([^\\/?#]+)/ -uricomponent +https",
            "||bing.test/ck/a*u=a1$doc,urlskip=?u /^a1(.*)$/ -safebase64",
            "||late.test/go?$urlskip=?to -base64,doc",
            "||name.test/jump.php?$urlskip=&1",
            "||bad.test^$doc",
            "||bad.test/go?$doc,urlskip=?to -blocked",
            "@@||go.test/stay$doc,urlskip",
        ]
        .join("\n");
        let (pages, rest) = sorted(&text, TRUSTED);
        assert_eq!(rest, ["||bad.test^$doc"]);
        let goal = |url: &str| pages.goal(url, false);
        assert_eq!(goal("https://go.test/?target=https%3A%2F%2Fnews.test%2Fa%3Fb%3D1&x=2").as_deref(), Some("https://news.test/a?b=1"));
        assert_eq!(goal("https://go.test/stay?target=https://news.test/"), None);
        assert_eq!(goal("https://mail.test/CL0/https:%2F%2Fnews.test%2Fb/1/0100-ab/x=1").as_deref(), Some("https://news.test/b"));
        assert_eq!(goal("https://a.short.test/3s/news.test%2Fc/AbC/x").as_deref(), Some("https://news.test/c"));
        assert_eq!(goal("https://bing.test/ck/a?x=1&u=a1aHR0cHM6Ly9uZXdzLnRlc3QvZA").as_deref(), Some("https://news.test/d"));
        assert_eq!(goal("https://late.test/go?to=aHR0cHM6Ly9uZXdzLnRlc3QvZQ==").as_deref(), Some("https://news.test/e"));
        assert_eq!(goal("https://name.test/jump.php?https%3A%2F%2Fnews.test%2F").as_deref(), Some("https://news.test/"));
        assert_eq!(goal("https://news.test/?target=https://x.test/"), None);
        // Not to programs, scripts or files, and not to nowhere.
        for to in ["javascript:alert(1)", "file:///etc/passwd", "mailto:a@b.test", "news.test", ""] {
            assert_eq!(goal(&format!("https://go.test/?target=http&target={to}")), None);
        }
        // Only if the rule says so from a page that is not to be opened.
        assert!(pages.goal("https://bad.test/go?to=https://news.test/", true).is_some());
        assert!(pages.goal("https://go.test/?target=https://news.test/", true).is_none());
        // Only lists that are trusted may lead elsewhere.
        assert_eq!(sorted(&text, Source::default()).0.goal("https://go.test/?target=https://x.test/", false), None);
    }
}
