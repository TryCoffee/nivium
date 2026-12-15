#!/bin/bash
# The user's own rules, those that CSS cannot express, and tracking codes in links. usage: [WORK=dir] [B=browser] rules.sh
. "$(dirname "$(realpath "$0")")/lib.sh"; serve; trap unserve EXIT; S=sub.news.localhost
config rules "https_only = false\nown_rules = [\"$S##.card:has-text(Sponsored)\", \"$S##.mark:upward(2)\", '$S##.card:matches-attr(\"data-kind\"=\"/^promo-/\")', \"$S##.gone:remove()\", \"$S##.loud:style(color: red)\", \"$S##.plain\", \"||$S^\$removeparam=utm_source\"]\n"
[ -d "$WORK/data-a" ] || go a plain "wait 14000" $U/ok.js
go a rules "wait 4000" $U/ok.js; go a rules "wait 10000" $U/rules.html; grep -a '^rule' "$WORK/log" | sort -u
