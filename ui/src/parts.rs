//! Parts of pages that the user has hidden for good ("Hide something on this page"). What they click is found and named in the
//! page itself (`chromium/parts.js`, in Chromium and Gecko). These are no filter rules: the names come from the page, and must
//! never be more than the name of a box in it.

use std::collections::BTreeMap;

/// For each site (as in `site::site`) what is hidden there, as CSS selectors.
pub type Parts = BTreeMap<String, Vec<String>>;

/// So many at most on a site.
pub const MOST: usize = 200;

/// Not a part: with what has covered the page, that it could not scroll is gone, too.
const SCROLLS: &str = "body";

/// Whether `parts.js` could have made it: "div#ad", "body > div.box > p:nth-of-type(2)". Nothing else is used, wherever it is from.
pub fn is_one(selector: &str) -> bool {
    selector == SCROLLS || selector.len() <= 2000 && selector.split(" > ").all(is_step) && !matches!(last(selector), "body" | "html")
}

/// How many parts that is.
pub fn count(selectors: &[String]) -> usize {
    selectors.iter().filter(|s| *s != SCROLLS).count()
}

/// What kind of element it is about.
fn last(selector: &str) -> &str {
    let step = selector.rsplit(" > ").next().unwrap_or_default();
    step.split(['.', '#', ':']).next().unwrap_or_default()
}

fn is_step(step: &str) -> bool {
    let (step, place) = match step.strip_suffix(')').map(|s| s.rsplit_once(":nth-of-type(")) {
        Some(Some(parts)) => parts,
        Some(None) => return false,
        None => (step, "1"),
    };
    let mut names = step.split(['.', '#']);
    let tag = names.next().unwrap_or_default();
    let tag = tag == "*" || tag.starts_with(|c: char| c.is_ascii_lowercase()) && tag.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
    tag && names.all(is_name) && (1..=5).contains(&place.len()) && place.bytes().all(|b| b.is_ascii_digit())
}

/// A class name or id that needs no escaping.
fn is_name(name: &str) -> bool {
    let first = name.strip_prefix('-').unwrap_or(name).chars().next();
    first.is_some_and(|c| c.is_ascii_alphabetic() || c == '_') && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// The rule that hides it, as `parts.js` has it, too. It outweighs the page's own: the `:not` always holds, and counts as two
/// ids. Where the element itself insists on being shown, it is at least out of sight and out of the way.
pub fn css(selector: &str) -> String {
    if selector == SCROLLS {
        return "html:not(#a#b){overflow-y:auto!important}\nbody:not(#a#b){overflow:visible!important}".into();
    }
    format!("{selector}:not(#a#b){{display:none!important;position:absolute!important;clip-path:inset(100%)!important;pointer-events:none!important}}")
}

/// A dialog has to go: while it is open, nothing else on the page works, even if it cannot be seen. As a rule for `hide.js`.
pub fn removal(selector: &str) -> Option<String> {
    (last(selector) == "dialog").then(|| serde_json::json!({ "selector": [{ "type": "css-selector", "arg": selector }], "action": { "type": "remove" } }).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_names_of_boxes() {
        for good in ["div#ad", "body > div.box > p:nth-of-type(2)", "my-box.a.b-2._c", "*.x", "aside.-x", "body > *:nth-of-type(12)", "body"] {
            assert!(is_one(good), "{good}");
        }
        for bad in [
            "", " ", "div >", "div > ", "div, body", "div{}", "div.a{display:block}", "div\n.b", "div.", "div#", "div.1a", "div:has(a)", "div:nth-of-type()", "div:nth-of-type(2", "div:nth-of-type(2n)",
            "div:nth-of-type(123456)", "a.b)", "DIV", "div[x]", "div.a\\{", "div.ą", "div  > p", "##div", "div.a:nth-of-type(1).b", "div/**/", "+js(x)", "div.--a", "*#a:nth-of-type(1):nth-of-type(2)", "body.a", "html", "html > body", "body:nth-of-type(1)",
        ] {
            assert!(!is_one(bad), "{bad}");
        }
        assert!(!is_one(&format!("div.{}", "a".repeat(2000))));
        assert_eq!(count(&["div.a".into(), "body".into(), "p#b".into()]), 2);
        assert!(removal("body > dialog.a").is_some_and(|r| r.contains(r#""arg":"body > dialog.a""#)) && removal("div.dialog").is_none());
    }
}
