//! Scripts that act where blocking a request cannot: YouTube's ads, for one, come from the same servers
//! as its videos, and are taken out of what its player is told. The filter lists say which script runs on
//! which site, with what settings (`blocker::script`); the scripts themselves are uBlock Origin's. So is what some pages
//! are given in place of something that is blocked ([`STAND_INS`]).
//!
//! They are code that runs inside pages, so: one version, each file checked by its SHA-256, read here. New
//! ones come only with a new version of this browser. They are GPL-3.0 and therefore not shipped, but
//! fetched when first needed, like the lists.

use base64::Engine as _;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::Path;

/// uBlock Origin 1.78.2.
const SOURCE: &str = "https://raw.githubusercontent.com/gorhill/uBlock/6e0acf8de00de87d8982f14ae58a4fdcab258b19/src/";
/// Below `js/` there. After an update of the version: sha256sum of each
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
    ("resources/prevent-clipboard-write.js", "b6e20d9983f55c1592c08c07d46434441a4c36094b0126cb5c2d1d8437090ec1"),
    ("resources/prevent-dialog.js", "904fcae08eb72ea2e1624650c7e24741fc80f717f8c2438367807fbca195821d"),
    ("resources/prevent-fetch.js", "46ab941003b999cb506201c786eaf428e78a4c3e519656f45361d7b0a1b6c887"),
    ("resources/prevent-innerHTML.js", "18719306c7beb87b5f09d5b241cf2ec893638e3fb96a93d2218cbde217bbee2d"),
    ("resources/prevent-navigation.js", "bd7031b200172aca316b489e4b4e95a52e891b1098b83c483a45f8cf7995ac49"),
    ("resources/prevent-settimeout.js", "4a5152c4cc9715183bc9e49c4e4e27a87f02b978de89b71c6a1586cc9cc15f95"),
    ("resources/prevent-xhr.js", "3619684e46f0cfc7a9f48553cc8e8f193c807b61a07e4b9e9a7ff043c242d9bf"),
    ("resources/proxy-apply.js", "7fb12b6e29dcdae0dcaa5709e76271bf6152eb0dfc7e55894ffceb3eafd8a4ca"),
    ("resources/replace-argument.js", "788b9ebc880231869ed3e594197dbe493d7e136ffb4d38df4195aab5882ca7bf"),
    ("resources/run-at.js", "12daa1b79691095b8ba782b77122ef68923ff2dd1020f3b1b008fc33adf95a6c"),
    ("resources/safe-self.js", "83cb27e451df70be39223d45279829e6a0966ad47b6013fa8aea2ae3d265c91b"),
    ("resources/scriptlets.js", "64a78f0ba08d9aba641e77e67e8dfea6b7031b69097c14042ae51ca4b676c0ee"),
    ("resources/set-constant.js", "827d8ca244d2fbcdb967592c9247958e9e6eb7ebbe7186d0165015093ced0ab9"),
    ("resources/shared.js", "26b04fa095d81230f46ac90addf6810a01bbf096f06afd14304dfbb9001995e2"),
    ("resources/spoof-css.js", "dd30b098802b23ef0b46c62d9242c0af49997a6d66afac54493791d7fbcee225"),
    ("resources/stack-trace.js", "7a912904f5816f09605cbafa6e40be595e520f96eeb8e267e4f628f29a9767db"),
    ("resources/utils.js", "a064befd7b565681876436f95501d183651fecc6705a0c41b6046840cce3ed68"),
    ("resources/vod.js", "8de2a299d79f51336ebaa5ac66c2c8f73e0ca34dfe562e1e18da557d0b594899"),
];
/// What pages get in place of something that is blocked, where they would not work without it, or would complain
/// (`$redirect=...` in the lists; `Verdict::StandIn`): an ad script that does nothing, say, or an empty picture. By file
/// below `web_accessible_resources/` there, with its other names (uBlock's `redirect-resources.js`). Left out: what needs
/// uBlock's own pages, what only rules of trusted lists may use, and two that Brave has as well.
const STAND_INS: [(&str, &str, &[&str]); 47] = [
    ("1x1.gif", "afe0dcfca292a0fae8bce08a48c14d3e59c9d82c6052ab6d48a22ecc6c48f277", &["1x1-transparent.gif"]),
    ("2x2.png", "adfa0c7de03bc3bea3de80b4a4514881c8b6296568f43a5acd5cd7a16fffd1c9", &["2x2-transparent.png"]),
    ("3x2.png", "c3fdb994f265ca41374d5aeeafefe0e0fe79b74508c7f09d26f6767971317eed", &["3x2-transparent.png"]),
    ("32x32.png", "36e10c1f70cbc992f98a0e75950e29f3de9b7fd21becd41a3fcba3751c9423b9", &["32x32-transparent.png"]),
    ("amazon_ads.js", "41901805f575d9d06608682999cf588b12c318face2ed04e8566ec8cbec4c610", &["amazon-adsystem.com/aax2/amzn_ads.js"]),
    ("amazon_apstag.js", "cf3f5c41c90134ff7ee66a471875b1e076384d789aa3827990ea99f00ee40231", &[]),
    ("ampproject_v0.js", "3efb1cbcf4fd2a33619747a923d19b486fb93092b9dd95114084e175b026daa0", &["ampproject.org/v0.js"]),
    ("adthrive_abd.js", "1a67bea76e55dc17057fae81f47ea478cd35e0c60aa101b57e76c73769931e35", &[]),
    ("chartbeat.js", "5e6add14da36b213c093e77fae622f2624cc3ec1ed77ef0a7da934a69a62288d", &["static.chartbeat.com/chartbeat.js"]),
    ("doubleclick_instream_ad_status.js", "eed0dc1fdb5d97ed188ae16fd5e1024a5bb744af47340346be2146300a6c54b9", &["doubleclick.net/instream/ad_status.js"]),
    ("empty", "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855", &[]),
    ("fingerprint2.js", "7552c3423619eb239d6042a91f8430cbe4f298b4de9c263954abbcda07ec9725", &[]),
    ("fingerprint3.js", "6fd5703f2bdd85932f18adc99f30d8736d2bf5f09b1dde6c129f4616259fc827", &[]),
    ("freestar_pubfig.js", "205fad364684d59722452d949451e95a3409fe35a494f00558add2525b690f7d", &[]),
    ("google-analytics_analytics.js", "6b4621868cac589a603fe1263aad242f67262ef971bdacaccc1a515cd0488466", &["google-analytics.com/analytics.js", "googletagmanager_gtm.js", "googletagmanager.com/gtm.js"]),
    ("google-analytics_cx_api.js", "b1bdb8c30c6744be3c68bba5de49df7a2f04d3d8b295f0a26ab1ade5af738139", &["google-analytics.com/cx/api.js"]),
    ("google-analytics_ga.js", "f0546767675ac7eff724521236be831e8753a7b8c15aa1c792d8121cb5311094", &["google-analytics.com/ga.js"]),
    ("google-analytics_inpage_linkid.js", "816b8366769981f63ebda4aed7796d51edaf81f219951a1ac1f16220e9f26fac", &["google-analytics.com/inpage_linkid.js"]),
    ("google-ima.js", "4bf8e398a46c982cd72ec1723e03f58784624da2f41caeeefb78e1fad1d47535", &["google-ima3"]),
    ("googlesyndication_adsbygoogle.js", "89a6ada664c308c37ad90d5eea2a4d999236699f8963c4463ce508f1283120a7", &["googlesyndication.com/adsbygoogle.js", "googlesyndication-adsbygoogle"]),
    ("googletagservices_gpt.js", "ae2b5bc9f94b7e612e74e340106c3f238a1cb9cce7b549fcd40ea515b26c695d", &["googletagservices.com/gpt.js", "googletagservices-gpt"]),
    ("hd-main.js", "49a25cfcbc2fafeda3d9051e380f3ca50eef4b195087494da7b74dd046a767d2", &[]),
    ("nitropay_ads.js", "180962cfdf1e2f2c8b7c2b194eb6249130eb9a7ace4a58e9bd59bbf59c62633a", &[]),
    ("nobab2.js", "3ee47f99116088a94e1c280d3cd6216a75513a9109a3876ed7926897ec7cfc96", &[]),
    ("noeval.js", "3cdd6f7412af4317374860533434959652db9e61633bdcae4755ad9039732bc6", &[]),
    ("noeval-silent.js", "bcb710ed7e64295cc8fe98b8611978e0801ffdce65107d1cb9c318339a5644d6", &["silent-noeval.js"]),
    ("nofab.js", "dd7684145ffe90180075aa4d98a7a457cbdc6b73295bea17c55bf230332cf056", &["fuckadblock.js-3.2.0"]),
    ("noop-0.1s.mp3", "fc84c6967318b8ade681bf82ca93e63ecd62e2a8430e1a6d2e12390e8017eaa8", &["noopmp3-0.1s", "abp-resource:blank-mp3"]),
    ("noop-0.5s.mp3", "74dceaeb010690bf7b68f20d89d3891c989d8d0bd9cd388a87096269fbe0915e", &[]),
    ("noop-1s.mp4", "a27edba0e34b2648a90a800ae94fdef3e39016d1b9bd6e54a31ede1f1cddfed0", &["noopmp4-1s", "abp-resource:blank-mp4"]),
    ("noop.css", "cccc5e8a9a7ad608a04f242530345694bd7150bd73315513284142b6a39ba4b7", &[]),
    ("noop.html", "cee0f0272bae8618bb36b96eae44057ad7ad8325afc0096e2477713b146e1adc", &["noopframe"]),
    ("noop.js", "5592bfa25de75c18ef0116cbb9990c122178b1efe5e076f1c45049a09d935a25", &["noopjs", "abp-resource:blank-js"]),
    ("noop.json", "44136fa355b3678a1146ad16f7e8649e94fb4fc21fe77e8310c060f61caaff8a", &["noopjson"]),
    ("noop.txt", "01ba4719c80b6fe911b091a7c05124b64eeece964e09c058ef8f9805daca546b", &["nooptext"]),
    ("noop-vast2.xml", "a8fb181a797b4e48bb5d239ab5030f33ed65ebf339e38a5131ce966331226cef", &["noopvast-2.0"]),
    ("noop-vast3.xml", "71a904ba726ae38a8aa08425bae824e9850452b5c41a182bdc526a139ba3a9bc", &["noopvast-3.0"]),
    ("noop-vast4.xml", "d06c733ba42b81cd66c7fcaabc75b51c59292cdbccdcfb6a88bf2b57d262047b", &["noopvast-4.0"]),
    ("noop-vmap1.xml", "fcc40f36d86c8f7146d4b2f0c1273cc46282c2c236303dabc172dfacfdf86508", &["noop-vmap1.0.xml", "noopvmap-1.0"]),
    ("optimizely.js", "e519649d1626bf4d73c59f31c4ec10821c58c9e312131aff12d2e88eed77f763", &[]),
    ("outbrain-widget.js", "8a7f3135798b4818da50f7e8d77564144f1054e68399e426af7f145446f5b7b6", &["widgets.outbrain.com/outbrain.js"]),
    ("piano-analytics.js", "b53897c0a853b71d7c0b1234ba5431f7253cbd2fd3a21d65bb1d3a68f2757df8", &[]),
    ("popads.js", "85700e488f782dde2eac664d8127399f7650832678188ecbde143e5482a0bf58", &["popads.net.js", "prevent-popads-net.js"]),
    ("popads-dummy.js", "7d9ea48fc2dbf1c680406d5335aa567f84967e91b10e823b7e2462ce531fa281", &[]),
    ("prebid-ads.js", "4ef4348e32fffdfa739b160f77d0b96fc4c861c089cfae8458275e30436179b3", &[]),
    ("scorecardresearch_beacon.js", "c177360b3723b924a168fc72ed728f924fe72e40cfc0c1d3fb5237849c590946", &["scorecardresearch.com/beacon.js"]),
    ("sensors-analytics.js", "976b60cda987b64505d8faa361a371720dbb5a78daffb280cc2f18d7e5a40278", &[]),
];
/// Brave's own scripts (MPL-2.0), ready made: they refuse cookies where a notice cannot just be hidden.
const BRAVE: (&str, &str) = (
    "https://raw.githubusercontent.com/brave/adblock-resources/b5bca2ff2c8f1ab34ca2c173a8f2ba44a5058b68/dist/resources.json",
    "eaf68e84ebcc5634af1dab369931c39f36b14739e50ab686fc4d0fff5e9c1e93",
);
/// Kept with the saved file: an update is fetched anew.
const VERSION: &str = "1.78.2+b5bca2ff";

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
        if found == sum { Ok(bytes) } else { Err(format!("{url} is not the file it should be")) }
    };
    let mut from: Vec<(String, &str)> = FILES.iter().map(|(name, sum)| (format!("{SOURCE}js/{name}"), *sum)).collect();
    from.extend(STAND_INS.iter().map(|(name, sum, _)| (format!("{SOURCE}web_accessible_resources/{name}"), *sum)));
    from.push((BRAVE.0.to_owned(), BRAVE.1));
    let found = crate::blocker::fetch_all(fetch, &from.iter().map(|(url, _)| url.as_str()).collect::<Vec<_>>());
    let mut files = from.iter().zip(found).map(|((url, sum), bytes)| whole(url, bytes, sum)).collect::<Result<Vec<_>, _>>()?;
    let brave = files.pop().unwrap_or_default();
    let stand_ins = files.split_off(FILES.len());
    let files = files.into_iter().map(String::from_utf8).collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())?;
    let mut scripts = read(&files);
    if scripts.len() < 100 {
        return Err("the scripts are not understood".into());
    }
    scripts.extend(STAND_INS.iter().zip(stand_ins).map(|((name, _, others), bytes)| stand_in(name, others, &bytes)));
    scripts.extend(serde_json::from_slice::<Vec<Value>>(&brave).map_err(|e| e.to_string())?);
    let save = |path: &Path, text: &str| std::fs::create_dir_all(dir).and_then(|_| std::fs::write(path, text)).map_err(|e| e.to_string());
    save(&path, &Value::Array(scripts).to_string())?;
    save(&stamp, VERSION)?;
    Ok(true)
}

/// One of [`STAND_INS`], as the `adblock` crate takes it.
fn stand_in(name: &str, others: &[&str], bytes: &[u8]) -> Value {
    let mime = match name.rsplit_once('.').map_or("", |(_, end)| end) {
        "js" => "application/javascript",
        "json" => "application/json",
        "html" => "text/html",
        "css" => "text/css",
        "xml" => "text/xml",
        "gif" => "image/gif",
        "png" => "image/png",
        "mp3" => "audio/mp3",
        "mp4" => "video/mp4",
        _ => "text/plain",
    };
    json!({ "kind": { "mime": mime }, "name": name, "aliases": others, "content": base64::engine::general_purpose::STANDARD.encode(bytes) })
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

    #[test]
    fn stand_ins_are_understood() {
        let all: Vec<Value> = STAND_INS.iter().map(|(name, _, others)| stand_in(name, others, b"x")).collect();
        let known = serde_json::from_value::<Vec<adblock::resources::Resource>>(Value::Array(all)).unwrap();
        assert!(known.iter().all(|r| r.kind.supports_redirect()));
        let names: Vec<&String> = known.iter().flat_map(|r| r.aliases.iter().chain([&r.name])).collect();
        assert_eq!(names.iter().collect::<std::collections::HashSet<_>>().len(), names.len());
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
