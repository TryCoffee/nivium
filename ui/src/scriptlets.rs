//! Scripts that act where blocking a request cannot: YouTube's ads, for one, come from the same servers
//! as its videos, and are taken out of what its player is told. The filter lists say which script runs on
//! which site, with what settings (`blocker::script`); the scripts themselves are uBlock Origin's.
//!
//! They are code that runs inside pages, so: one version, each file checked by its SHA-256, read here. New
//! ones come only with a new version of this browser. They are GPL-3.0 and therefore not shipped, but
//! fetched when first needed, like the lists.

use base64::Engine as _;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::Path;

/// uBlock Origin 1.77.4.
const SOURCE: &str = "https://raw.githubusercontent.com/gorhill/uBlock/107ff911f2c091fb38ef9b3d3c7e84e2d0eb18fa/src/js/";
/// Below `SOURCE`. After an update of the version: sha256sum of each
const FILES: [(&str, &str); 35] = [
    ("arglist-parser.js", "57dbdf89705f59d79bb20189c8b1c784ea4105323d0bcd07eec74e818cc8c106"),
    ("urlskip.js", "1d71ddafee30b70137e603e32c79b5ae65af65e7b71f4b61ae65301d76216d6d"),
    ("jsonpath.js", "2accde5c2b714e96b22e9811cd7accb6a964b5144a26c9586073560e648ead44"),
    ("resources/abort-current-script.js", "820b2234576b91a7d71b8ff380a03d604a561a83a0ad7334900d146b616e380d"),
    ("resources/attribute.js", "c8cfbf5f44baa8d80f8150218540d50fce0a6d4f65823ec15648ae105603a90e"),
    ("resources/base.js", "5eb0f5c20866149f99537e64959c51c466f9b43cd4fde1682ae0534a4096a4b8"),
    ("resources/cookie.js", "31cf19e9dd0f6e5c957e9e952647e1bc7094ff603303924625c3c530a009a315"),
    ("resources/create-html.js", "0d8025aa3748395c6d0c7bd1b7487a2d2d8b1632e109b509576341cb7254fedf"),
    ("resources/href-sanitizer.js", "b17df68062d8d87240c970763c10e891224961759b6178cb7c58e1ade2ed7bfc"),
    ("resources/json-edit.js", "56887ef336b10aec5319ac62deb9ce4800314d2893cddae512f531e2d18eb161"),
    ("resources/json-prune.js", "e4f13cc99cb4ae8428de4889135ed5f62e30f02c397f3f5f4b2941189bd76ced"),
    ("resources/localstorage.js", "ea2ebb44b8189fb4c98e08a86c2ac6afde781c6b3d6af03195b8fcaeaef89ced"),
    ("resources/noeval.js", "0b42472114120bd586410d0bbfd912c198de1abb0b3b62d11183ff6b893e5731"),
    ("resources/object-prune.js", "fc68ac88bcadc6774c0a1a3d87b142a9062d804dc5f0f87bb18a7d48c690d135"),
    ("resources/parse-replace.js", "fca20f23d68dfc906a02838330e26d1123dce48fcdaa086b37dba5c0d5b38e57"),
    ("resources/prevent-addeventlistener.js", "ce919028953e4cb4a49db61e0649d475ccab7b3cf150c77aeb001305a384b8c8"),
    ("resources/prevent-bab.js", "ef5762c46a193211b335e0cb2ea439865cb98cb9cd4df8a90b159ddd35a66094"),
    ("resources/prevent-clipboard-write.js", "d9e753154dd92972c87c3e93bff6547178947df4cac1736818fa50e0bc0d4a62"),
    ("resources/prevent-dialog.js", "904fcae08eb72ea2e1624650c7e24741fc80f717f8c2438367807fbca195821d"),
    ("resources/prevent-fetch.js", "46ab941003b999cb506201c786eaf428e78a4c3e519656f45361d7b0a1b6c887"),
    ("resources/prevent-innerHTML.js", "18719306c7beb87b5f09d5b241cf2ec893638e3fb96a93d2218cbde217bbee2d"),
    ("resources/prevent-navigation.js", "bd7031b200172aca316b489e4b4e95a52e891b1098b83c483a45f8cf7995ac49"),
    ("resources/prevent-settimeout.js", "4a5152c4cc9715183bc9e49c4e4e27a87f02b978de89b71c6a1586cc9cc15f95"),
    ("resources/prevent-xhr.js", "3619684e46f0cfc7a9f48553cc8e8f193c807b61a07e4b9e9a7ff043c242d9bf"),
    ("resources/proxy-apply.js", "7fb12b6e29dcdae0dcaa5709e76271bf6152eb0dfc7e55894ffceb3eafd8a4ca"),
    ("resources/replace-argument.js", "667a602eee73ced208f9f42a6eba85300a0fb81b6dedbd6abbbc1a974a6cde10"),
    ("resources/run-at.js", "12daa1b79691095b8ba782b77122ef68923ff2dd1020f3b1b008fc33adf95a6c"),
    ("resources/safe-self.js", "75739a88e26b0c389d800e1c145cb7ea9def918136a99cf0c0fe1455729d27d8"),
    ("resources/scriptlets.js", "fadafd1f9b3b25ccfe29b98fb791014c169fd6337edd58d63fbe3633bfb50b91"),
    ("resources/set-constant.js", "827d8ca244d2fbcdb967592c9247958e9e6eb7ebbe7186d0165015093ced0ab9"),
    ("resources/shared.js", "26b04fa095d81230f46ac90addf6810a01bbf096f06afd14304dfbb9001995e2"),
    ("resources/spoof-css.js", "dd30b098802b23ef0b46c62d9242c0af49997a6d66afac54493791d7fbcee225"),
    ("resources/stack-trace.js", "7a912904f5816f09605cbafa6e40be595e520f96eeb8e267e4f628f29a9767db"),
    ("resources/utils.js", "9d8781cc4ae1e16aa5330f18377addcbd2cd8f67d86edc20136f73df5ac2e40d"),
    ("resources/vod.js", "8de2a299d79f51336ebaa5ac66c2c8f73e0ca34dfe562e1e18da557d0b594899"),
];
/// Brave's own scripts (MPL-2.0), ready made: they refuse cookies where a notice cannot just be hidden.
const BRAVE: (&str, &str) = (
    "https://raw.githubusercontent.com/brave/adblock-resources/b5bca2ff2c8f1ab34ca2c173a8f2ba44a5058b68/dist/resources.json",
    "eaf68e84ebcc5634af1dab369931c39f36b14739e50ab686fc4d0fff5e9c1e93",
);
/// Kept with the saved file: an update is fetched anew.
const VERSION: &str = "1.77.4+b5bca2ff";

/// Fetches the scripts, unless they are there already. Whether that changed anything, or that it failed.
pub fn renew(dir: &Path, fetch: crate::blocker::Fetch) -> Result<bool, String> {
    let path = dir.join(crate::blocker::SCRIPTS);
    let stamp = dir.join("scripts.version");
    if path.exists() && std::fs::read_to_string(&stamp).is_ok_and(|v| v == VERSION) {
        return Ok(false);
    }
    let whole = |url: &str, bytes: Option<Vec<u8>>, sum: &str| {
        let bytes = bytes.ok_or_else(|| format!("{url} cannot be fetched"))?;
        let found: String = Sha256::digest(&bytes).iter().map(|b| format!("{b:02x}")).collect();
        if found != sum {
            return Err(format!("{url} is not the file it should be"));
        }
        String::from_utf8(bytes).map_err(|_| format!("{url} is not text"))
    };
    let mut from: Vec<(String, &str)> = FILES.iter().map(|(name, sum)| (format!("{SOURCE}{name}"), *sum)).collect();
    from.push((BRAVE.0.to_owned(), BRAVE.1));
    let found = crate::blocker::fetch_all(fetch, &from.iter().map(|(url, _)| url.as_str()).collect::<Vec<_>>());
    let mut files = from.iter().zip(found).map(|((url, sum), bytes)| whole(url, bytes, sum)).collect::<Result<Vec<_>, _>>()?;
    let brave = files.pop().unwrap_or_default();
    let mut scripts = read(&files);
    if scripts.len() < 100 {
        return Err("the scripts are not understood".into());
    }
    scripts.extend(serde_json::from_str::<Vec<Value>>(&brave).map_err(|e| e.to_string())?);
    let save = |path: &Path, text: &str| std::fs::create_dir_all(dir).and_then(|_| std::fs::write(path, text)).map_err(|e| e.to_string());
    save(&path, &Value::Array(scripts).to_string())?;
    save(&stamp, VERSION)?;
    Ok(true)
}

/// The scripts as the `adblock` crate takes them. In uBlock's files each is a function at the beginning of
/// a line, and a list of facts about it (`registerScriptlet(function, { name: ... })`, or the same with the
/// function among the facts).
fn read(files: &[String]) -> Vec<Value> {
    let mut code: HashMap<&str, String> = HashMap::new();
    let mut facts: Vec<(String, &str)> = vec![];
    for file in files {
        let mut lines = file.lines();
        while let Some(line) = lines.next() {
            let bare = line.strip_prefix("export ").unwrap_or(line);
            let words: Vec<&str> = bare.split([' ', '(']).collect();
            let named = match words[..] {
                ["function" | "class", name, ..] | ["async", "function", name, ..] => Some(name),
                _ => None,
            };
            let open = line.strip_prefix("registerScriptlet(").and_then(|l| l.strip_suffix(", {")).map(str::trim_end).or_else(|| (line == "builtinScriptlets.push({").then_some(""));
            if named.is_none() && open.is_none() {
                continue;
            }
            let mut text = bare.to_owned();
            // To the bracket that closes it, at the beginning of a line.
            if !line.ends_with('}') {
                for line in lines.by_ref() {
                    text.push('\n');
                    text.push_str(line);
                    if line.starts_with('}') {
                        break;
                    }
                }
            }
            if let Some(name) = named {
                code.insert(name, text);
            } else if let Some(function) = open {
                facts.push((text, function));
            }
        }
    }
    // What each function is called in the lists.
    let of = |text: &str, function: &str| if function.is_empty() { fact(text, "fn").unwrap_or_default() } else { function.to_owned() };
    let names: HashMap<String, String> = facts.iter().filter_map(|(text, f)| Some((of(text, f), fact(text, "name")?))).collect();
    let script = |(text, function): &(String, &str)| {
        let name = fact(text, "name")?;
        let code = code.get(of(text, function).as_str())?;
        let needs: Vec<String> = several(text, "dependencies").into_iter().map(|d| names.get(&d).cloned().unwrap_or(d)).collect();
        Some(json!({
            "kind": { "mime": if name.ends_with(".fn") { "fn/javascript" } else { "application/javascript" } },
            "name": name,
            "aliases": several(text, "aliases"),
            "dependencies": needs,
            "permission": u8::from(text.contains("requiresTrust: true")),
            "content": base64::engine::general_purpose::STANDARD.encode(code),
        }))
    };
    facts.iter().filter_map(script).collect()
}

/// `key: 'value',` or `key: value,`
fn fact(text: &str, key: &str) -> Option<String> {
    let line = text.lines().find_map(|l| l.trim().strip_prefix(key)?.strip_prefix(": "))?;
    Some(line.trim_end_matches(',').trim_matches('\'').to_owned())
}

/// `key: [ 'one', two, ],` on one line or several.
fn several(text: &str, key: &str) -> Vec<String> {
    let Some((_, rest)) = text.split_once(&format!("{key}: [")) else { return vec![] };
    let list = rest.split(']').next().unwrap_or_default();
    list.split([',', '\n']).map(|e| e.trim().trim_matches('\'')).filter(|e| !e.is_empty() && !e.starts_with("//")).map(str::to_owned).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_both_forms() {
        let a = "/* x */\nexport function aFn(\n    b\n) {\n    if ( b ) {\n    }\n}\nregisterScriptlet(aFn, {\n    name: 'a.fn',\n});\n";
        let b = "builtinScriptlets.push({\n    name: 'trusted-b.js',\n    requiresTrust: true,\n    aliases: [\n        'tb.js',\n    ],\n    fn: b,\n    dependencies: [\n        aFn, 'c.fn',\n    ],\n});\nfunction b() {\n    aFn();\n}\n";
        let scripts = read(&[a.into(), b.into()]);
        assert_eq!(scripts.len(), 2);
        assert_eq!(scripts[0]["kind"]["mime"], "fn/javascript");
        assert_eq!(scripts[1]["name"], "trusted-b.js");
        assert_eq!(scripts[1]["permission"], 1);
        assert_eq!(scripts[1]["aliases"], json!(["tb.js"]));
        assert_eq!(scripts[1]["dependencies"], json!(["a.fn", "c.fn"]));
        let code = base64::engine::general_purpose::STANDARD.decode(scripts[0]["content"].as_str().unwrap()).unwrap();
        assert!(code.starts_with(b"function aFn(") && code.ends_with(b"\n}"));
    }

    /// Against uBlock's own reading of its files: `UBLOCK=dir/of/src/js EXPECTED=json cargo test -- --ignored`.
    #[test]
    #[ignore]
    fn reads_all_of_ublock() {
        let dir = std::env::var("UBLOCK").unwrap();
        let files: Vec<String> = FILES.iter().map(|(f, _)| std::fs::read_to_string(format!("{dir}/{f}")).unwrap()).collect();
        let expected: Vec<Value> = serde_json::from_str(&std::fs::read_to_string(std::env::var("EXPECTED").unwrap()).unwrap()).unwrap();
        let found = read(&files);
        for e in &expected {
            let f = found.iter().find(|f| f["name"] == e["name"]).unwrap_or_else(|| panic!("missing: {}", e["name"]));
            for key in ["kind", "aliases", "dependencies", "content"] {
                assert_eq!(f[key], e[key], "{key} of {}", e["name"]);
            }
            assert_eq!(f["permission"], e.get("permission").cloned().unwrap_or(json!(0)), "{}", e["name"]);
        }
        assert_eq!(found.len(), expected.len());
    }
}
