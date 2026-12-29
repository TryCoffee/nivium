//! The filter lists the user can choose from, besides those that are always in use (`blocker.rs`). Who
//! keeps them is said in `about`; where they are, in `from`. Which are right for whom follows Brave's
//! catalogue (https://github.com/brave/adblock-resources).

use crate::blocker::File;
use crate::pages::Source;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Group {
    Annoyances,
    YouTube,
    Harmful,
    Privacy,
    Languages,
}

impl Group {
    pub const ALL: [Group; 5] = [Group::Annoyances, Group::YouTube, Group::Harmful, Group::Privacy, Group::Languages];

    pub fn name(self) -> &'static str {
        match self {
            Group::Annoyances => "Annoyances",
            Group::YouTube => "YouTube without",
            Group::Harmful => "Harmful sites",
            Group::Privacy => "Privacy and family",
            Group::Languages => "Ads on sites in other languages",
        }
    }
}

pub struct List {
    pub id: &'static str,
    pub name: &'static str,
    pub about: &'static str,
    pub group: Group,
    /// It is on if the system speaks one of these.
    pub languages: &'static [&'static str],
    /// In use unless the user switches it off.
    pub on: bool,
    /// It may use the scripts that can do more than take something away.
    pub scripts: bool,
    pub from: &'static [&'static str],
}

impl List {
    /// Whether it is in use: as the user chose, else as it is meant.
    pub fn is_on(&self, chosen: &BTreeMap<String, bool>) -> bool {
        chosen.get(self.id).copied().unwrap_or_else(|| self.on || self.languages.iter().any(|l| languages().contains(*l)))
    }
}

/// The languages the system is set to ("pl").
fn languages() -> &'static std::collections::HashSet<String> {
    static FOUND: std::sync::OnceLock<std::collections::HashSet<String>> = std::sync::OnceLock::new();
    FOUND.get_or_init(|| {
        let vars = ["LANGUAGE", "LC_ALL", "LC_MESSAGES", "LANG"].map(|v| std::env::var(v).unwrap_or_default());
        vars.iter().flat_map(|v| v.split(':')).filter_map(|l| Some(l.get(..2)?.to_lowercase())).collect()
    })
}

/// What the blocker must fetch for these choices. `own`: addresses of lists the user added.
pub fn files(chosen: &BTreeMap<String, bool>, own: &[String]) -> Vec<File> {
    let lists = ALL.iter().filter(|l| l.is_on(chosen)).flat_map(|l| l.from.iter().map(|url| File::new(url, Source { trusted: l.scripts, harmful: l.group == Group::Harmful })));
    lists.chain(own.iter().map(|url| File::new(url, Source::default()))).collect()
}

pub const ALL: &[List] = &[
    List {
        id: "cookie-notices",
        name: "Cookie notices",
        about: "Hides \"We use cookies\" questions, or refuses for you where it can. EasyList Cookie, uBlock Origin, Brave",
        group: Group::Annoyances,
        languages: &[],
        on: true,
        scripts: true,
        from: &[
            "https://secure.fanboy.co.nz/fanboy-cookiemonster_ubo.txt",
            "https://ublockorigin.github.io/uAssets/filters/annoyances-cookies.txt",
            "https://raw.githubusercontent.com/brave/adblock-lists/master/brave-lists/brave-cookie-specific.txt",
            "https://raw.githubusercontent.com/brave/adblock-lists/master/brave-lists/brave-elc-resources.txt",
            "https://raw.githubusercontent.com/brave/adblock-lists/master/brave-lists/brave-cookie-notice-blocker-exceptions.txt",
        ],
    },
    List {
        id: "app-promos",
        name: "\"Get our app\" banners",
        about: "Fanboy's Mobile Notifications",
        group: Group::Annoyances,
        languages: &[],
        on: true,
        scripts: true,
        from: &[
            "https://secure.fanboy.co.nz/fanboy-mobile-notifications.txt",
        ],
    },
    List {
        id: "newsletters",
        name: "Newsletter pop-ups",
        about: "Fanboy's Anti-Newsletter",
        group: Group::Annoyances,
        languages: &[],
        on: false,
        scripts: true,
        from: &[
            "https://secure.fanboy.co.nz/fanboy-newsletter.txt",
        ],
    },
    List {
        id: "distractions",
        name: "Other distractions",
        about: "Surveys, moving boxes, pop-ups inside pages. Fanboy's Annoyances, uBlock Origin. Large",
        group: Group::Annoyances,
        languages: &[],
        on: false,
        scripts: true,
        from: &[
            "https://secure.fanboy.co.nz/fanboy-annoyance_ubo.txt",
            "https://ublockorigin.github.io/uAssets/filters/annoyances-others.txt",
        ],
    },
    List {
        id: "ai",
        name: "AI suggestions",
        about: "Fanboy's Anti-AI Suggestions",
        group: Group::Annoyances,
        languages: &[],
        on: false,
        scripts: true,
        from: &[
            "https://raw.githubusercontent.com/easylist/easylist/master/fanboy-addon/fanboy_ai_suggestions.txt",
        ],
    },
    List {
        id: "chat",
        name: "Chat boxes",
        about: "Support chats in the corner. Fanboy's Anti-Chat Apps",
        group: Group::Annoyances,
        languages: &[],
        on: false,
        scripts: true,
        from: &[
            "https://raw.githubusercontent.com/easylist/easylist/master/fanboy-addon/fanboy_chatapps_third-party.txt",
        ],
    },
    List {
        id: "social",
        name: "Social media buttons",
        about: "Like and share buttons, which also track. Fanboy's Social",
        group: Group::Annoyances,
        languages: &[],
        on: false,
        scripts: true,
        from: &[
            "https://easylist-downloads.adblockplus.org/fanboy-social.txt",
        ],
    },
    List {
        id: "yt-shorts",
        name: "Shorts",
        about: "Brave",
        group: Group::YouTube,
        languages: &[],
        on: false,
        scripts: true,
        from: &[
            "https://raw.githubusercontent.com/brave/adblock-lists/master/brave-lists/yt-shorts.txt",
        ],
    },
    List {
        id: "yt-playables",
        name: "Games (Playables)",
        about: "EasyList",
        group: Group::YouTube,
        languages: &[],
        on: false,
        scripts: true,
        from: &[
            "https://raw.githubusercontent.com/easylist/easylist/master/custom-lists/youtube-playables.txt",
        ],
    },
    List {
        id: "yt-autodubbed",
        name: "Automatically dubbed videos",
        about: "EasyList",
        group: Group::YouTube,
        languages: &[],
        on: false,
        scripts: true,
        from: &[
            "https://raw.githubusercontent.com/easylist/easylist/master/custom-lists/youtube-autodubbed.txt",
        ],
    },
    List {
        id: "yt-end",
        name: "Boxes over the end of videos",
        about: "EasyList",
        group: Group::YouTube,
        languages: &[],
        on: false,
        scripts: true,
        from: &[
            "https://raw.githubusercontent.com/easylist/easylist/master/custom-lists/youtube-endscreen-elements.txt",
        ],
    },
    List {
        id: "yt-members",
        name: "Members-only videos",
        about: "EasyList",
        group: Group::YouTube,
        languages: &[],
        on: false,
        scripts: true,
        from: &[
            "https://raw.githubusercontent.com/easylist/easylist/master/custom-lists/youtube-membersonly.txt",
        ],
    },
    List {
        id: "yt-thumbnails",
        name: "Thumbnail pictures",
        about: "EasyList",
        group: Group::YouTube,
        languages: &[],
        on: false,
        scripts: true,
        from: &[
            "https://raw.githubusercontent.com/easylist/easylist/master/custom-lists/youtube-nothumbnails.txt",
        ],
    },
    List {
        id: "badware",
        name: "Scams, fakes and malware",
        about: "Warns before such a page opens. uBlock Origin",
        group: Group::Harmful,
        languages: &[],
        on: true,
        scripts: true,
        from: &[
            "https://ublockorigin.github.io/uAssets/filters/badware.txt",
        ],
    },
    List {
        id: "malware-servers",
        name: "Servers that spread malware right now",
        about: "The same. URLhaus, by abuse.ch",
        group: Group::Harmful,
        languages: &[],
        on: true,
        scripts: false,
        from: &[
            "https://malware-filter.gitlab.io/urlhaus-filter/urlhaus-filter-agh-online.txt",
        ],
    },
    List {
        id: "ad-servers",
        name: "More servers of ads and trackers",
        about: "Peter Lowe's list",
        group: Group::Privacy,
        languages: &[],
        on: true,
        scripts: false,
        from: &[
            "https://pgl.yoyo.org/adservers/serverlist.php?hostformat=adblockplus&showintro=1&mimetype=plaintext",
        ],
    },
    List {
        id: "tracking-links",
        name: "Tracking codes in links",
        about: "Takes them out of addresses (utm_source, fbclid and the like). AdGuard",
        group: Group::Privacy,
        languages: &[],
        on: false,
        scripts: false,
        from: &[
            "https://raw.githubusercontent.com/AdguardTeam/FiltersRegistry/master/filters/filter_17_TrackParam/filter.txt",
        ],
    },
    List {
        id: "adult",
        name: "Adult sites",
        about: "HaGeZi. Large",
        group: Group::Privacy,
        languages: &[],
        on: false,
        scripts: false,
        from: &[
            "https://cdn.jsdelivr.net/gh/hagezi/dns-blocklists@latest/adblock/nsfw.txt",
        ],
    },
    List {
        id: "lang-ar",
        name: "Arabic",
        about: "Liste AR",
        group: Group::Languages,
        languages: &["ar"],
        on: false,
        scripts: false,
        from: &[
            "https://easylist-downloads.adblockplus.org/Liste_AR.txt",
        ],
    },
    List {
        id: "lang-bg",
        name: "Bulgarian",
        about: "Bulgarian Adblock list",
        group: Group::Languages,
        languages: &["bg"],
        on: false,
        scripts: false,
        from: &[
            "https://stanev.org/abp/adblock_bg.txt",
        ],
    },
    List {
        id: "lang-zh",
        name: "Chinese",
        about: "AdGuard Chinese",
        group: Group::Languages,
        languages: &["zh"],
        on: false,
        scripts: false,
        from: &[
            "https://filters.adtidy.org/extension/ublock/filters/224.txt",
        ],
    },
    List {
        id: "lang-cs",
        name: "Czech and Slovak",
        about: "EasyList Czech and Slovak",
        group: Group::Languages,
        languages: &["cs", "sk"],
        on: false,
        scripts: false,
        from: &[
            "https://raw.githubusercontent.com/tomasko126/easylistczechandslovak/master/filters.txt",
        ],
    },
    List {
        id: "lang-nl",
        name: "Dutch",
        about: "AdGuard Dutch",
        group: Group::Languages,
        languages: &["nl"],
        on: false,
        scripts: false,
        from: &[
            "https://filters.adtidy.org/extension/ublock/filters/8.txt",
        ],
    },
    List {
        id: "lang-et",
        name: "Estonian",
        about: "Eesti saitidele kohandatud filter",
        group: Group::Languages,
        languages: &["et"],
        on: false,
        scripts: false,
        from: &[
            "https://ubo-et.lepik.io/list.txt",
        ],
    },
    List {
        id: "lang-fi",
        name: "Finnish",
        about: "EasyList Finnish",
        group: Group::Languages,
        languages: &["fi"],
        on: false,
        scripts: false,
        from: &[
            "https://raw.githubusercontent.com/finnish-easylist-addition/finnish-easylist-addition/gh-pages/Finland_adb.txt",
        ],
    },
    List {
        id: "lang-fr",
        name: "French",
        about: "AdGuard Français",
        group: Group::Languages,
        languages: &["fr"],
        on: false,
        scripts: false,
        from: &[
            "https://filters.adtidy.org/extension/ublock/filters/16.txt",
        ],
    },
    List {
        id: "lang-de",
        name: "German",
        about: "EasyList Germany",
        group: Group::Languages,
        languages: &["de"],
        on: false,
        scripts: false,
        from: &[
            "https://easylist-downloads.adblockplus.org/easylistgermany.txt",
        ],
    },
    List {
        id: "lang-el",
        name: "Greek",
        about: "Greek AdBlock Filter",
        group: Group::Languages,
        languages: &["el"],
        on: false,
        scripts: false,
        from: &[
            "https://raw.githubusercontent.com/kargig/greek-adblockplus-filter/master/void-gr-filters.txt",
        ],
    },
    List {
        id: "lang-he",
        name: "Hebrew",
        about: "EasyList Hebrew",
        group: Group::Languages,
        languages: &["he"],
        on: false,
        scripts: false,
        from: &[
            "https://raw.githubusercontent.com/easylist/EasyListHebrew/master/EasyListHebrew.txt",
            "https://raw.githubusercontent.com/easylist/EasyListHebrew/master/EasyListHebrew-uBO.txt",
        ],
    },
    List {
        id: "lang-hi",
        name: "Hindi and others of India",
        about: "IndianList",
        group: Group::Languages,
        languages: &["hi"],
        on: false,
        scripts: false,
        from: &[
            "https://easylist-downloads.adblockplus.org/indianlist.txt",
        ],
    },
    List {
        id: "lang-hu",
        name: "Hungarian",
        about: "Hufilter",
        group: Group::Languages,
        languages: &["hu"],
        on: false,
        scripts: false,
        from: &[
            "https://cdn.jsdelivr.net/gh/hufilter/hufilter@gh-pages/hufilter-ublock.txt",
        ],
    },
    List {
        id: "lang-is",
        name: "Icelandic",
        about: "Icelandic ABP List",
        group: Group::Languages,
        languages: &["is"],
        on: false,
        scripts: false,
        from: &[
            "https://raw.githubusercontent.com/brave/adblock-lists/master/custom/is.txt",
        ],
    },
    List {
        id: "lang-id",
        name: "Indonesian",
        about: "ABPindo",
        group: Group::Languages,
        languages: &["id"],
        on: false,
        scripts: false,
        from: &[
            "https://raw.githubusercontent.com/heradhis/indonesianadblockrules/master/subscriptions/abpindo.txt",
        ],
    },
    List {
        id: "lang-it",
        name: "Italian",
        about: "EasyList Italy",
        group: Group::Languages,
        languages: &["it"],
        on: false,
        scripts: false,
        from: &[
            "https://easylist-downloads.adblockplus.org/easylistitaly.txt",
        ],
    },
    List {
        id: "lang-ja",
        name: "Japanese",
        about: "Adguard Japanese filters 日本用フィルタ",
        group: Group::Languages,
        languages: &["ja"],
        on: false,
        scripts: false,
        from: &[
            "https://filters.adtidy.org/extension/ublock/filters/7.txt",
        ],
    },
    List {
        id: "lang-ko",
        name: "Korean",
        about: "List KR",
        group: Group::Languages,
        languages: &["ko"],
        on: false,
        scripts: false,
        from: &[
            "https://cdn.jsdelivr.net/npm/@filteringdev/filterslists-ko@latest/dist/filterslist-uBlockOrigin-classic.txt",
        ],
    },
    List {
        id: "lang-lv",
        name: "Latvian",
        about: "Latvian List",
        group: Group::Languages,
        languages: &["lv"],
        on: false,
        scripts: false,
        from: &[
            "https://raw.githubusercontent.com/Latvian-List/adblock-latvian/master/lists/latvian-list.txt",
        ],
    },
    List {
        id: "lang-lt",
        name: "Lithuanian",
        about: "EasyList Lithuania",
        group: Group::Languages,
        languages: &["lt"],
        on: false,
        scripts: false,
        from: &[
            "https://raw.githubusercontent.com/EasyList-Lithuania/easylist_lithuania/master/easylistlithuania.txt",
        ],
    },
    List {
        id: "lang-mk",
        name: "Macedonian",
        about: "Macedonian adBlock Filters",
        group: Group::Languages,
        languages: &["mk"],
        on: false,
        scripts: false,
        from: &[
            "https://raw.githubusercontent.com/DeepSpaceHarbor/Macedonian-adBlock-Filters/master/Filters",
        ],
    },
    List {
        id: "lang-nordic",
        name: "Norwegian and Danish",
        about: "Dandelion Sprout's Nordic filters",
        group: Group::Languages,
        languages: &["nb", "nn", "no", "da"],
        on: false,
        scripts: false,
        from: &[
            "https://raw.githubusercontent.com/DandelionSprout/adfilt/master/NorwegianList.txt",
        ],
    },
    List {
        id: "lang-fa",
        name: "Persian",
        about: "PersianBlocker",
        group: Group::Languages,
        languages: &["fa"],
        on: false,
        scripts: false,
        from: &[
            "https://raw.githubusercontent.com/MasterKia/PersianBlocker/main/PersianBlockerAds.txt",
            "https://raw.githubusercontent.com/MasterKia/PersianBlocker/main/PersianBlockerTrackers.txt",
            "https://raw.githubusercontent.com/MasterKia/PersianBlocker/main/PersianBlockerCensor.txt",
            "https://raw.githubusercontent.com/MasterKia/PersianBlocker/main/PersianBlockerHalfPrice.txt",
            "https://raw.githubusercontent.com/MasterKia/PersianBlocker/main/PersianBlockerMalware.txt",
            "https://raw.githubusercontent.com/MasterKia/PersianBlocker/main/PersianBlockerPhishing.txt",
            "https://raw.githubusercontent.com/MasterKia/PersianBlocker/main/PersianBlockerMobile.txt",
        ],
    },
    List {
        id: "lang-pl",
        name: "Polish",
        about: "Oficjalne Polskie Filtry do AdBlocka",
        group: Group::Languages,
        languages: &["pl"],
        on: false,
        scripts: false,
        from: &[
            "https://easylist-downloads.adblockplus.org/easylistpolish.txt",
            "https://raw.githubusercontent.com/MajkiIT/polish-ads-filter/master/polish-adblock-filters/adblock.txt",
        ],
    },
    List {
        id: "lang-ro",
        name: "Romanian",
        about: "Romanian Ad (ROad) Block List Light",
        group: Group::Languages,
        languages: &["ro"],
        on: false,
        scripts: false,
        from: &[
            "https://raw.githubusercontent.com/tcptomato/ROad-Block/master/road-block-filters-light.txt",
            "https://raw.githubusercontent.com/tcptomato/ROad-Block/master/road-ubo.txt",
        ],
    },
    List {
        id: "lang-ru",
        name: "Russian",
        about: "RU List",
        group: Group::Languages,
        languages: &["ru", "uk", "be"],
        on: false,
        scripts: false,
        from: &[
            "https://easylist-downloads.adblockplus.org/advblock.txt",
            "https://raw.githubusercontent.com/easylist/ruadlist/master/js-fixes-experimental.txt",
        ],
    },
    List {
        id: "lang-sl",
        name: "Slovenian",
        about: "Slovenian List",
        group: Group::Languages,
        languages: &["sl"],
        on: false,
        scripts: false,
        from: &[
            "https://raw.githubusercontent.com/betterwebleon/slovenian-list/master/filters.txt",
        ],
    },
    List {
        id: "lang-es",
        name: "Spanish",
        about: "EasyList Spanish",
        group: Group::Languages,
        languages: &["es"],
        on: false,
        scripts: false,
        from: &[
            "https://easylist-downloads.adblockplus.org/easylistspanish.txt",
        ],
    },
    List {
        id: "lang-pt",
        name: "Portuguese",
        about: "AdGuard Spanish/Portuguese",
        group: Group::Languages,
        languages: &["pt"],
        on: false,
        scripts: false,
        from: &[
            "https://filters.adtidy.org/extension/ublock/filters/9.txt",
        ],
    },
    List {
        id: "lang-sv",
        name: "Swedish",
        about: "Frellwit's Swedish Filter",
        group: Group::Languages,
        languages: &["sv"],
        on: false,
        scripts: false,
        from: &[
            "https://raw.githubusercontent.com/lassekongo83/Frellwits-filter-lists/master/Frellwits-Swedish-Filter.txt",
        ],
    },
    List {
        id: "lang-th",
        name: "Thai",
        about: "EasyList Thailand",
        group: Group::Languages,
        languages: &["th"],
        on: false,
        scripts: false,
        from: &[
            "https://raw.githubusercontent.com/easylist-thailand/easylist-thailand/master/subscription/easylist-thailand.txt",
        ],
    },
    List {
        id: "lang-tr",
        name: "Turkish",
        about: "AdGuard Turkish",
        group: Group::Languages,
        languages: &["tr"],
        on: false,
        scripts: false,
        from: &[
            "https://filters.adtidy.org/extension/ublock/filters/13.txt",
        ],
    },
    List {
        id: "lang-vi",
        name: "Vietnamese",
        about: "ABPVN",
        group: Group::Languages,
        languages: &["vi"],
        on: false,
        scripts: false,
        from: &[
            "https://raw.githubusercontent.com/abpvn/abpvn/master/filter/abpvn_ublock.txt",
        ],
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sound() {
        let mut seen = std::collections::HashSet::new();
        assert!(ALL.iter().all(|l| seen.insert(l.id) && !l.from.is_empty() && l.from.iter().all(|u| u.starts_with("https://"))));
    }

    #[test]
    fn the_user_decides() {
        let shorts = ALL.iter().find(|l| l.id == "yt-shorts").unwrap();
        let cookies = ALL.iter().find(|l| l.id == "cookie-notices").unwrap();
        let chosen = BTreeMap::from([("yt-shorts".to_owned(), true), ("cookie-notices".to_owned(), false)]);
        assert!(!shorts.is_on(&BTreeMap::new()) && cookies.is_on(&BTreeMap::new()));
        assert!(shorts.is_on(&chosen) && !cookies.is_on(&chosen));
        assert!(files(&chosen, &["https://example.com/a.txt".into()]).len() >= 2);
    }
}
