//! What filter lists say that the `adblock` crate does not know. About whole pages: ads that open as a page of their own
//! (`$popup`), links that lead to their goal only by way of a tracker, with the goal in the address (`$urlskip`), and
//! whether a page to warn of is just such a tracker (`$reason`). About single requests: rules for the page's very own server,
//! or for any but that (`$strict1p`, `$strict3p`), and what is to be left alone (`$cname`, `$redirect-rule` without a name,
//! `#@#` for all sites).
//!
//! [`Sorter`] takes those out of the lists, and turns them into rules the crate does know, in small sets of their own. The
//! rest it hands back, with the options for which the crate would drop a whole rule said in its own words.

use adblock::Engine;
use adblock::lists::{FilterSet, ParseOptions};
use adblock::request::Request;
use base64::Engine as _;
use std::collections::{HashMap, HashSet};

/// What a rule can be for, as options of it.
const KINDS: [&str; 26] = [
    "all", "beacon", "css", "doc", "document", "font", "frame", "image", "inline-font", "inline-script", "media", "object", "object-subrequest", "other", "ping",
    "popunder", "popup", "script", "stylesheet", "subdocument", "websocket", "xhr", "xmlhttprequest", "webrtc", "genericblock", "elemhide",
];
/// With one of these a rule does something else than block.
const CHANGES: [&str; 12] =
    ["csp", "removeparam", "redirect", "redirect-rule", "rewrite", "replace", "uritransform", "permissions", "urlskip", "generichide", "ghide", "cname"];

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
    trackers: String,
    same: String,
    other: String,
    named: String,
    bare: String,
    shown: HashSet<String>,
}

pub struct Pages {
    popups: Engine,
    detours: Engine,
    /// By the rule in `detours`.
    steps: HashMap<String, Vec<Step>>,
    /// Pages to warn of only because they follow people.
    trackers: Engine,
    /// For requests to the very server that the page came from; and to any other.
    same: Engine,
    other: Engine,
    /// What is not looked at behind its name.
    named: Engine,
    /// What gets nothing in its place when it is blocked.
    bare: Engine,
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

    /// The list without what others say is not to be hidden anywhere: often it is only there to see whether it gets hidden.
    pub fn without_shown(&self, text: String) -> String {
        if self.shown.is_empty() {
            return text;
        }
        let everywhere = |sites: &str| sites.is_empty() || sites.split(',').all(|s| s.starts_with('~'));
        let shown = |line: &str| {
            line.starts_with(['#', '~']) && line.split_once("##").is_some_and(|(sites, what)| everywhere(sites) && self.shown.contains(what))
        };
        let mut rest = String::with_capacity(text.len());
        text.lines().filter(|line| !shown(line)).for_each(|line| add(&mut rest, &[line]));
        rest
    }

    /// `None`: it stays as it is.
    fn rule(&mut self, line: &str, from: Source) -> Option<String> {
        if let Some(what) = line.strip_prefix("#@#") {
            self.shown.insert(what.to_owned());
            return Some(String::new());
        }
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
        // Why, in words for the user, with commas maybe.
        let (options, reason) = without_reason(options);
        let options: Vec<&str> = options.split(',').filter(|o| !o.is_empty()).collect();
        let has = |names: &[&str]| options.iter().any(|o| names.contains(&o.split('=').next().unwrap_or_default()));
        if has(&["popup", "all"]) && !has(&CHANGES) {
            add(&mut self.popups, &[&for_pages(pattern, &options)]);
        }
        if reason.is_some_and(|r| r == "tracker") {
            add(&mut self.trackers, &[&for_pages(pattern, &options)]);
        }
        if let Some(pattern) = pattern.strip_prefix("@@") {
            // Without a name: for whatever would be put there.
            if let Some(word) = options.iter().find(|o| ["cname", "redirect-rule", "redirect"].contains(o)) {
                let others: Vec<&str> = options.iter().copied().filter(|o| o != word).collect();
                add(if *word == "cname" { &mut self.named } else { &mut self.bare }, &[&with_options(pattern, &others)]);
                return Some(String::new());
            }
        }
        let strict = |o: &str| match o {
            "strict1p" | "strict-first-party" => Some(true),
            "strict3p" | "strict-third-party" => Some(false),
            _ => None,
        };
        let server = options.iter().find_map(|o| strict(o));
        let pop = has(&["popup", "popunder"]);
        // What a page may load is said of pages anyway.
        let limits = has(&["csp"]) && has(&["doc", "document"]);
        if !pop && !limits && server.is_none() && !has(&["denyallow", "ehide"]) {
            return reason.map(|_| with_options(pattern, &options));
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
                _ if strict(option).is_some() => {}
                _ if option == "ehide" => kept.push("ghide"),
                _ => kept.push(option),
            }
        }
        let to = (!to.is_empty()).then(|| format!("to={}", to.join("|")));
        kept.extend(to.as_deref());
        let rule = with_options(pattern, &kept);
        match server {
            Some(same) => add(if same { &mut self.same } else { &mut self.other }, &[&rule]),
            None => return Some(rule),
        }
        Some(String::new())
    }

    pub fn done(self) -> Pages {
        // The rule that matched has to be known only for the links.
        let engine = |text: String, which: bool| {
            let mut set = FilterSet::new(which);
            set.add_filter_list(text, ParseOptions::default());
            Engine::new_with_filter_set(set)
        };
        Pages {
            popups: engine(self.popups, false),
            detours: engine(self.detours, true),
            steps: self.steps,
            trackers: engine(self.trackers, false),
            same: engine(self.same, false),
            other: engine(self.other, false),
            named: engine(self.named, false),
            bare: engine(self.bare, false),
        }
    }
}

/// The options without `reason=...`, and what it says. In quotes, it may have commas.
fn without_reason(options: &str) -> (std::borrow::Cow<'_, str>, Option<&str>) {
    const WORD: &str = "reason=";
    let Some(at) = options.find(WORD).filter(|at| *at == 0 || options[..*at].ends_with(',')) else { return (options.into(), None) };
    let text = &options[at + WORD.len()..];
    let end = match text.strip_prefix('"') {
        Some(inner) => inner.find('"').map_or(text.len(), |end| end + 2),
        None => text.find(',').unwrap_or(text.len()),
    };
    ([&options[..at], &text[end..]].concat().into(), Some(text[..end].trim_matches('"')))
}

fn with_options(pattern: &str, options: &[&str]) -> String {
    if options.is_empty() { pattern.to_owned() } else { format!("{pattern}${}", options.join(",")) }
}

/// The server in an address, without its port.
fn server(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let rest = &rest[..rest.find(['/', '?', '#']).unwrap_or(rest.len())];
    let host = rest.rsplit_once('@').map_or(rest, |(_, host)| host);
    host.rsplit_once(':').filter(|(_, port)| port.bytes().all(|b| b.is_ascii_digit())).map_or(host, |(host, _)| host)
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

    /// Whether a page to warn of is one that only sees who comes by, and sends them on.
    pub fn follows(&self, url: &str) -> bool {
        Request::new(url, url, "document", "GET").is_ok_and(|r| self.trackers.check_network_request(&r).should_block())
    }

    /// What the rules say that go by the very server of the page at `source`: whether to block this, and whether to let it
    /// through although others would block it.
    pub fn by_server(&self, request: &Request, url: &str, source: &str) -> (bool, bool) {
        let rules = if server(url) == server(source) { &self.same } else { &self.other };
        let result = rules.check_network_request_subset(request, false, true);
        (result.should_block(), result.exception.is_some())
    }

    /// Whether it does not matter what other names the server of this has.
    pub fn as_named(&self, request: &Request) -> bool {
        self.named.check_network_request(request).should_block()
    }

    /// Whether this gets nothing in its place when it is blocked.
    pub fn bare(&self, request: &Request) -> bool {
        self.bare.check_network_request(request).should_block()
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
    fn takes_notes_for_what_they_are() {
        let list = "||bad.test^$doc,reason=malicious\n||fake.test^$all,reason=\"Not, by far, the real one\"\n||hop.test^$doc,reason=tracker\n||say.test^$reason=x,script\n||a.test^$doc";
        let (pages, rest) = sorted(list, TRUSTED);
        assert_eq!(rest, ["||bad.test^$doc", "||fake.test^$all", "||hop.test^$doc", "||say.test^$script", "||a.test^$doc"]);
        assert!(pages.follows("https://go.hop.test/x?y") && !pages.follows("https://bad.test/") && !pages.follows("https://a.test/"));
        assert!(pages.popup("https://fake.test/", "https://news.test/"));
    }

    #[test]
    fn knows_what_is_to_be_left_alone() {
        let list = "@@||shop.test^$cname\n@@||ads.test/a.js$script,redirect-rule,domain=news.test\n@@||ads.test/b.js$redirect-rule=noopjs\n@@||x.test^$script";
        let (pages, rest) = sorted(list, TRUSTED);
        assert_eq!(rest, ["@@||ads.test/b.js$redirect-rule=noopjs", "@@||x.test^$script"]);
        let ask = |url: &str, source: &str| Request::new(url, source, "script", "GET").unwrap();
        assert!(pages.as_named(&ask("https://cdn.shop.test/a.js", "https://shop.test/")) && !pages.as_named(&ask("https://x.test/", "https://shop.test/")));
        assert!(pages.bare(&ask("https://ads.test/a.js", "https://news.test/")) && !pages.bare(&ask("https://ads.test/a.js", "https://b.test/")));
    }

    #[test]
    fn tells_the_same_server_from_the_same_site() {
        let list = "/\\/z-\\d+$/$script,1p,strict1p\n*$script,1p,strict3p,domain=video.test\n@@||video.test/fine.js$script,strict3p";
        let (pages, rest) = sorted(list, TRUSTED);
        assert!(rest.is_empty());
        let ask = |url: &str, source: &str| pages.by_server(&Request::new(url, source, "script", "GET").unwrap(), url, source);
        assert_eq!(ask("https://www.news.test/z-12", "https://www.news.test/a?b=https://x.test/"), (true, false));
        assert_eq!(ask("https://cdn.news.test/z-12", "https://www.news.test/a"), (false, false));
        assert_eq!(ask("https://cdn.video.test/x.js", "https://video.test"), (true, false));
        assert_eq!(ask("https://video.test/x.js", "https://video.test/a"), (false, false));
        assert_eq!(ask("https://video.test/fine.js", "https://www.video.test/a"), (false, true));
        assert_eq!(["https://a.test", "https://u:p@a.test:8/x@y", "a.test?x"].map(server), ["a.test"; 3]);
    }

    #[test]
    fn hides_no_bait() {
        let mut sorter = Sorter::default();
        let list = sorter.sort("##.ad-slot\n~a.test,~b.test##.ad-slot\nc.test##.ad-slot\n##.other\n||x.test^", Source::default());
        assert_eq!(sorter.sort("#@#.ad-slot\nd.test#@#.other", TRUSTED), "d.test#@#.other\n");
        assert_eq!(sorter.without_shown(list), "c.test##.ad-slot\n##.other\n||x.test^\n");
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
