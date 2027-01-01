#!/bin/bash
# Tabs that are not loaded: those of the last session until they are looked at, and those nobody has looked at for long
# (sleep_after: here three seconds). What must not sleep, and that a page comes back where it was. Page: pages/nap.html.
# usage: [WORK=dir] [B=browser] [JOBS=n] sleep.sh. Exit code: how many failed.
. "$(dirname "$(realpath "${BASH_SOURCE[0]}")")/lib.sh"
sleep_jobs="shown_again gk_shown_again nap gk_nap nap_not gk_nap_not nap_typed gk_nap_typed nap_title gk_nap_title nap_load gk_nap_load late gk_late nap_never gk_ends gk_stays cr_ends cr_quick cr_dies"
bye="ctrl 16; gone 8"
# nap_tab NAME: a command that loads the page of that name in a new tab.
nap_tab() { echo "ctrl 20; wait 400; type ${U#http://}/nap.html?$1; key 28; until 15 ^nap $1 there; wait 300"; }
# alive NAME A B: whether that page still said something between two marks.
alive() { [ "$(between "$2" "$3" | grep -c "^nap $1 beat")" -gt 0 ] && echo yes || echo no; }
nap_config() { config nap "https_only = false\ndefault_engine = \"$1\"\nsleep_after = ${2:-0.05}\n$3"; }
nap_in() {   # it sleeps, and comes back where it was
  nap_config "$1"
  go a nap "until 20 ^nap A there; key 49; until 10 ^nap B there; move 1200 900; scroll 20; until 5 ^nap B scrolled; $(nap_tab C); wait 6500; $(mark asleep); wait 2500; shot @/asleep.raw; $(mark still); ctrl 15; until 15 2x ^nap B there; wait 700; shot @/woken.raw; $(mark back); move 28 66; click; until 15 2x ^nap A there; wait 300; $(mark end); $bye" "$U/nap.html?A"
  check "$1: a tab nobody looks at sleeps, the one on screen does not" "$(alive B asleep still) $(alive C asleep still)" "no yes"
  check "$1: shown again, it is where it was, with its history and what the site kept for it" "$(between still back | grep -a '^nap B there')" "nap B there, below, 2 pages, kept A, field empty"
  # Its mark in the tab: still (a page that loads has one that turns), and fainter than that of the tab on screen.
  local bar dim awake; bar=$(python3 "$K/screen.py" colour "$WORK/asleep.raw" 900 25); dim=$(python3 "$K/screen.py" colour "$WORK/asleep.raw" 25 25); awake=$(python3 "$K/screen.py" colour "$WORK/woken.raw" 25 25)
  check "$1: asleep, its mark is a faint dot ($dim on $bar, awake $awake)" "$([ "$dim" != "$bar" ] && [ "$dim" != "$awake" ] && echo yes)" yes
  check "$1: and it goes back" "$(between back end | grep -c '^nap A there')" 1
}
shown_again_in() {   # a tab that was left long ago (in Gecko its window is tiny by then, and what it had drawn is gone): there at once, and it noticed nothing
  config "$1" "https_only = false\ndefault_engine = \"$1\"\n"; local i shots=
  for i in 1 2 3 4 5 6 7 8 9; do shots="$shots; shot @/back$i.raw"; done
  go a "$1" "until 20 ^left One there; wait 300; ctrl 20; wait 400; type ${U#http://}/left.html?Two:b5d3ff; key 28; until 20 ^left Two there; wait 12500; $(mark back); move 60 25; click$shots; until 5 ^left One visible; wait 700; shot @/back.raw; $(mark end); $bye" "$U/left.html?One:cfeccf"
  check "$1: shown again, a page is there at once: nothing blank in between" "$(for i in 1 2 3 4 5 6 7 8 9 ''; do python3 "$K/screen.py" near "$WORK/back$i.raw" 8 700 before:b5d3ff there:cfeccf white:ffffff ours:fafafb black:000000 dark:1c1b22; done | grep -v before | uniq | paste -sd' ')" there
  check "$1: and it noticed nothing" "$(sed '1,/^left One there/d' "$WORK/log" | grep -acE '^left One (resized|media|scrolled|box)')" 0
}
shown_again() { shown_again_in Chromium; }; gk_shown_again() { shown_again_in Gecko; }
nap() { nap_in Chromium; }; gk_nap() { nap_in Gecko; }
nap_not_in() {   # what must not sleep: typed text, a page that would ask, sound, a pinned tab, a page that has news
  nap_config "$1"
  go a nap "wait 800; do $K/silence.sh; ctrl 38; wait 300; type ${U#http://}/nap.html?Z; key 28; until 20 ^nap Z there; $(nap_tab T); key 23; wait 200; type hello; $(nap_tab O); key 24; $(nap_tab S); key 31; until 5 ^nap S sound plays; $(nap_tab P); move 1000 24; rclick; wait 600; tap 0 0 2560 700 Pin; wait 500; $(nap_tab N); key 20; $(nap_tab C); wait 8000; $(mark asleep); wait 2500; shot @/awake.raw; $(mark still); ctrl 16; wait 1200; key 28; gone 8"
  check "$1: asleep: only the page with nothing to lose" "$(for t in Z T O S P N C; do echo -n "$t $(alive $t asleep still) "; done)" "Z no T yes O yes S yes P yes N yes C yes "
}
nap_not() { nap_not_in Chromium; }; gk_nap_not() { nap_not_in Gecko; }
nap_typed_in() {   # text that is gone again does not keep a page awake, text that still stands does, wherever it is: F, full of frames, searched, T has it in its field, E in an editor in a frame, H where nobody can look, L where no script runs
  nap_config "$1"
  go a nap "until 20 ^nap F there; key 50; until 9 ^nap frame there; key 23; wait 200; type hello; key 28; until 5 ^nap F searched; $(nap_tab T); key 23; wait 200; type hello; $(nap_tab E); key 18; wait 400; type hello; $(nap_tab H); key 46; wait 400; type hello; $(nap_tab L); key 38; until 5 ^nap L locked; move 150 380; click; wait 300; type hello; wait 300; shot @/locked.raw; $(nap_tab C); wait 7500; $(mark asleep); wait 2500; $(mark still); $bye" "$U/nap.html?F"
  check "$1: a search does not keep a page awake, text still in it does" "$(for t in F T E H L; do echo -n "$t $(alive $t asleep still) "; done)" "F no T yes E yes H yes L yes "
}
nap_typed() { nap_typed_in Chromium; }; gk_nap_typed() { nap_typed_in Gecko; }
nap_title_in() {   # a title changed unseen keeps it awake only until it is looked at
  nap_config "$1" 0.2
  go a nap "until 20 ^nap V there; key 22; until 5 ^nap V key u; $(nap_tab C); until 9 ^nap V retitled; wait 300; ctrl 15; until 5 ^nap V visible; wait 700; $(nap_tab D); wait 20500; $(mark asleep); wait 2500; $(mark still); $bye" "$U/nap.html?V"
  check "$1: a tab whose title has changed unseen sleeps once it was looked at" "$(grep -ac '^nap V retitled' "$WORK/log") $(alive V asleep still)" "1 no"
}
nap_title() { nap_title_in Chromium; }; gk_nap_title() { nap_title_in Gecko; }
nap_load_in() {   # a download goes on to its end: in Chromium the tab stays awake for it, in Gecko it does not need the tab
  nap_config "$1"
  go a nap "until 20 ^nap A there; key 32; until 5 ^nap A key d; wait 500; $(nap_tab C); wait 5500; $(mark asleep); wait 1500; $(mark still); wait 6000; $bye" "$U/nap.html?A"
  check "$1: a download in a tab nobody looks at arrives whole (the tab awake: $2)" "$(alive A asleep still) $(stat -c %s "$WORK/downloads/"* | paste -sd' ')" "$2 40000000"
}
nap_load() { nap_load_in Chromium yes; }; gk_nap_load() { nap_load_in Gecko no; }
# geckos NAME: a command that notes how many of Gecko's processes there are now.
geckos() { printf 'n=0; for e in /proc/[0-9]*/environ; do p=${e//[!0-9]/}; tr "\\0" "\\n" 2>/dev/null < $e | grep -qxF "XDG_DATA_HOME=%s" && grep -q firefox /proc/$p/cmdline && n=$((n + 1)); done; echo "geckos %s $n" >> "%s"\n' "$WORK/data-a" "$1" "$WORK/log" > "$WORK/geckos-$1"; echo "do @/geckos-$1"; }
gecko_says() { grep -a ^geckos "$WORK/log" | awk '{print ($3 > 0 ? "runs" : "gone")}' | paste -sd' '; }
gk_ends() {   # short of memory, Gecko ends once its last tab sleeps, and the tab comes back as it was, in a new one: with its history, its place and the cookies that live as long as the browser
  config nap "https_only = false\ndefault_engine = \"Gecko\"\nsleep_after = 0.05\n[site_engines]\n\"127.0.0.1\" = \"Chromium\"\n"
  sed -E 's/^(MemAvailable: *)[0-9]+/\11000/' /proc/meminfo > "$WORK/meminfo"; printf '#!/bin/bash\nexec bwrap --dev-bind / / --ro-bind "%s" /proc/meminfo "%s" "$@"\n' "$WORK/meminfo" "$B" > "$WORK/short"; chmod +x "$WORK/short"; local B=$WORK/short
  go a nap "until 20 ^nap A there; key 49; until 10 ^nap B there; move 1200 900; scroll 20; until 5 ^nap B scrolled; $(geckos one); ctrl 20; wait 400; type 127.0.0.1:$PORT/nap.html?C; key 28; until 15 ^nap C there; wait 11000; $(geckos two); $(mark back); ctrl 15; until 20 2x ^nap B there; wait 700; shot @/woken.raw; move 28 66; click; until 15 2x ^nap A there; $(geckos three); $(mark end); $bye" "$U/nap.html?A"
  check "Short of memory, Gecko ends when its last tab sleeps, and runs again for it" "$(gecko_says)" "runs gone runs"
  check "The tab is where it was, with its history and what the site kept for it" "$(between back end | grep -a '^nap B there')" "nap B there, below, 2 pages, kept A, field empty"
  check "And with the cookies that live as long as the browser" "$(between back end | grep -a '^nap . cookie' | sort -u | paste -sd'|')" "nap A cookie A|nap B cookie A"
}
gk_stays() {   # with memory enough it stays for a tab that sleeps, as it would take long to start; without a tab it stays for a download, and ends after it
  config nap "https_only = false\nsleep_after = 0.05\n[site_engines]\n\"news.localhost\" = \"Gecko\"\n\"sub.news.localhost\" = \"Gecko\"\n"
  go a nap "until 20 ^nap A there; ctrl 20; wait 400; type 127.0.0.1:$PORT/nap.html?C; key 28; until 15 ^nap C there; wait 10000; $(mark asleep); $(geckos one); wait 1500; $(mark still); ctrl 15; until 15 2x ^nap A there; key 32; until 5 ^nap A key d; wait 500; ctrl 17; wait 5000; $(geckos two); wait 11000; $(geckos three); $bye" "$U/nap.html?A"
  check "Gecko stays for a tab that sleeps, and for a download after its last tab has been closed; then it ends" "$(alive A asleep still) $(gecko_says) $(stat -c %s "$WORK/downloads/"* | paste -sd' ')" "no runs runs gone 40000000"
}
# chromiums NAME: as geckos, for Chromium's own program (engines/chromium).
chromiums() { printf 'n=0; for e in /proc/[0-9]*/environ; do p=${e//[!0-9]/}; tr "\\0" "\\n" 2>/dev/null < $e | grep -qxF "XDG_DATA_HOME=%s" && grep -q browser-chromium /proc/$p/cmdline && n=$((n + 1)); done; echo "chromiums %s $n" >> "%s"\n' "$WORK/data-a" "$1" "$WORK/log" > "$WORK/chromiums-$1"; echo "do @/chromiums-$1"; }
chromium_says() { grep -a ^chromiums "$WORK/log" | awk '{print ($3 > 0 ? "runs" : "gone")}' | paste -sd' '; }
CR_SOME="https_only = false\ndefault_engine = \"Gecko\"\nsleep_after = 0.05\n[site_engines]\n\"127.0.0.1\" = \"Chromium\"\n"
cr_tab() { echo "ctrl 20; wait 400; type 127.0.0.1:$PORT/nap.html?$1; key 28; until 15 ^nap $1 there"; }
cr_ends() {   # Chromium starts for its first tab and ends after its last, but not before a download has arrived; what sites kept is there the next time
  config nap "$CR_SOME"
  go a nap "until 20 ^nap A there; $(chromiums none); $(cr_tab B); $(chromiums one); key 32; until 5 ^nap B key d; wait 500; ctrl 17; wait 5000; $(chromiums loads); wait 11000; $(chromiums over); $(mark again); $(cr_tab C); $(chromiums again); $(mark end); $bye" "$U/nap.html?A"
  check "Chromium runs for its tabs and their downloads only, and starts again" "$(chromium_says) $(stat -c %s "$WORK/downloads/"* | paste -sd' ')" "gone runs runs gone runs 40000000"
  check "Chromium keeps what a site put there" "$(between again end | grep -a '^nap C stays')" "nap C stays B"
}
cr_quick() {   # a new tab at any moment while it ends: it opens, in this Chromium or the next
  config nap "$CR_SOME"; local i steps=
  # Three seconds after the last tab it is told to end, which takes it some tenths of a second.
  for i in 2700 2900 3000 3100 3200 3300 3500; do steps+="ctrl 17; wait $i; ctrl 20; wait 100; type 127.0.0.1:$PORT/nap.html?q$i; key 28; until 15 ^nap q$i there; "; done
  go a nap "until 20 ^nap A there; $(cr_tab B); $steps $bye" "$U/nap.html?A"
  check "A tab opened while Chromium ends" "$(grep -ac '^nap q[0-9]* there, at the top, 1 pages, kept q[0-9]*, field empty' "$WORK/log")" 7
}
cr_dies() {   # Chromium's program is killed: its tabs say so and come back, the others notice nothing
  config nap "${CR_SOME/0.05/5}"
  printf 'for e in /proc/[0-9]*/environ; do p=${e//[!0-9]/}; tr "\\0" "\\n" 2>/dev/null < $e | grep -qxF "XDG_DATA_HOME=%s" && grep -q browser-chromium /proc/$p/cmdline && ! grep -q -- --type= /proc/$p/cmdline && kill -9 $p; done; true\n' "$WORK/data-a" > "$WORK/kill"
  go a nap "until 20 ^nap A there; $(cr_tab B); key 32; until 5 ^nap B key d; wait 1000; $(mark kill); do @/kill; wait 2000; shot @/dead.raw; $(mark dead); wait 1500; $(chromiums dead); $(mark reload); key 63; until 15 2x ^nap B there; wait 500; shot @/back.raw; $(mark back); wait 1500; $(chromiums back); ctrl 15; wait 600; key 23; type hello; $(mark end); $bye" "$U/nap.html?A"
  check "Chromium killed: its tab says so" "$(python3 "$K/screen.py" text "$WORK/dead.raw" 0 300 2560 700 | grep -c 'Chromium has stopped')" 1
  check "Chromium killed: Gecko's tab goes on, and nothing of Chromium is left" "$(alive A dead reload) $(alive B dead reload) $(chromium_says)" "yes no gone runs"
  check "Chromium killed: Reload brings the tab back, with what the site kept" "$(between reload end | grep -a '^nap B stays') $(alive B back end)" "nap B stays B yes"
  check "Chromium killed: a file that did not arrive is not kept" "$(command ls -A "$WORK/downloads" | wc -l)" 0
}
nap_never() {   # switched off
  nap_config Gecko 0
  go a nap "until 20 ^nap A there; $(nap_tab C); wait 8000; $(mark asleep); wait 2000; $(mark still); $bye" "$U/nap.html?A"
  check "Sleep switched off: no tab does" "$(alive A asleep still)" yes
}
late_in() {   # after a restart only the tab on screen loads, the same one as before; the others when they are looked at
  nap_config "$1" 30 'restore_tabs = true\n'
  go a nap "until 20 ^nap A there; $(nap_tab B); $(nap_tab C); ctrlshift 15; wait 600; $bye" "$U/nap.html?A"
  go a nap "until 20 ^nap B there; wait 3000; shot @/late.raw; $(mark one); ctrl 15; until 15 ^nap C there; $(mark two); $bye"
  check "$1: after a restart only the tab used last loads" "$(sed '/^mark one$/,$d' "$WORK/log" | grep -a there | cut -d' ' -f2 | paste -sd' ')" B
  check "$1: the others have their titles" "$(python3 "$K/screen.py" tabs "$WORK/late.raw" 0 2560 | tr -d ' ')" "Apple|Banana|Cherry"
  check "$1: another one loads when it is shown" "$(between one two | grep -a there | cut -d' ' -f2 | paste -sd' ')" C
  go a nap "until 20 ^nap C there; wait 1500; $(mark one); ctrl 17; until 15 ^nap [AB] there; wait 1500; $(mark two); $bye"
  check "$1: closing it loads the next one, no more; all three were kept" "$(between one two | grep -ac there) $(times there)" "1 2"
}
late() { late_in Chromium; }; gk_late() { late_in Gecko; }
sleep_sheet() { sheet 1100 nap/asleep nap/woken gk_nap/asleep gk_nap/woken nap_not/awake late/late; mv "$WORK/sheet.png" "$WORK/sleep.png"; echo "Look at $WORK/sleep.png: Chromium: a tab asleep (fainter mark), awake; Gecko: the same; pages that stay awake; after a restart."; }
long="cr_ends cr_quick cr_dies gk_ends gk_stays nap_not gk_nap_not late gk_late $long"
[ "${BASH_SOURCE[0]}" = "$0" ] || return 0
together $sleep_jobs; sleep_sheet; echo "$fails failed."; exit "$fails"
