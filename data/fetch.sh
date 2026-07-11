#!/bin/sh
# Fetch source texts, tagged originals, lexicons, and fonts into ./data.
# Everything here is public domain or CC BY 4.0. Run from the repo root:
#   sh data/fetch.sh
set -eu
cd "$(dirname "$0")"

fetch() {
    # fetch URL DEST
    [ -f "$2" ] && { echo "have $2"; return; }
    echo "fetching $2 ..."
    curl -fsSL -o "$2" "$1"
}

# ---------------------------------------------------------------------------
# English translations (public domain) — from seven1m/open-bibles
# ---------------------------------------------------------------------------

# World English Bible — USFX (modern English)
fetch "https://raw.githubusercontent.com/seven1m/open-bibles/master/eng-web.usfx.xml" eng-web.usfx.xml

# King James Version — OSIS (clean footnote markup)
fetch "https://raw.githubusercontent.com/seven1m/open-bibles/master/eng-kjv.osis.xml" eng-kjv.osis.xml

# American Standard Version — USFX (optional)
fetch "https://raw.githubusercontent.com/seven1m/open-bibles/master/eng-asv.usfx.xml" eng-asv.usfx.xml || true

# ---------------------------------------------------------------------------
# Tagged originals + lexicons — STEPBible-Data (CC BY 4.0, STEPBible.org)
#   TAGNT  Greek NT, tagged (2 files: a single file is too large for GitHub)
#   TAHOT  Hebrew OT, tagged (4 files, spanning the canon)
#   TBESG  brief Greek lexicon; TBESH brief Hebrew lexicon (keyed by Strong's)
# The filenames contain spaces; curl handles the URL-encoded forms below.
# ---------------------------------------------------------------------------
STEP="https://raw.githubusercontent.com/STEPBible/STEPBible-Data/master"
AMALG="$STEP/Translators%20Amalgamated%20OT%2BNT"
LEX="$STEP/Lexicons"

# Greek NT (note: these two use a "CC-BY.txt" suffix, with a hyphen)
fetch "$AMALG/TAGNT%20Mat-Jhn%20-%20Translators%20Amalgamated%20Greek%20NT%20-%20STEPBible.org%20CC-BY.txt" tagnt-Mat-Jhn.txt
fetch "$AMALG/TAGNT%20Act-Rev%20-%20Translators%20Amalgamated%20Greek%20NT%20-%20STEPBible.org%20CC-BY.txt" tagnt-Act-Rev.txt

# Hebrew OT (these use "CC BY.txt", with a space)
for part in Gen-Deu Jos-Est Job-Sng Isa-Mal; do
    fetch "$AMALG/TAHOT%20$part%20-%20Translators%20Amalgamated%20Hebrew%20OT%20-%20STEPBible.org%20CC%20BY.txt" "tahot-$part.txt"
done

# Lexicons
fetch "$LEX/TBESG%20-%20Translators%20Brief%20lexicon%20of%20Extended%20Strongs%20for%20Greek%20-%20STEPBible.org%20CC%20BY.txt" tbesg.txt
fetch "$LEX/TBESH%20-%20Translators%20Brief%20lexicon%20of%20Extended%20Strongs%20for%20Hebrew%20-%20STEPBible.org%20CC%20BY.txt" tbesh.txt

# ---------------------------------------------------------------------------
# Fonts (SIL Open Font License) — needed to render Greek and Hebrew glyphs.
# The GUI loads any .ttf/.otf found in ./data/fonts or, as a fallback,
# $XDG_DATA_HOME/lampstand/fonts. We stage them in ./data/fonts here.
# ---------------------------------------------------------------------------
mkdir -p fonts
NOTO="https://raw.githubusercontent.com/notofonts/notofonts.github.io/main/fonts"
fetch "$NOTO/NotoSans/hinted/ttf/NotoSans-Regular.ttf"             fonts/NotoSans-Regular.ttf
fetch "$NOTO/NotoSansHebrew/hinted/ttf/NotoSansHebrew-Regular.ttf" fonts/NotoSansHebrew-Regular.ttf

cat <<'MSG'

done. Now ingest — English first:

  cargo run --release -- ingest --format usfx --code WEB --name "World English Bible"      data/eng-web.usfx.xml
  cargo run --release -- ingest --format osis --code KJV --name "King James Version"       data/eng-kjv.osis.xml
  cargo run --release -- ingest --format usfx --code ASV --name "American Standard Version" data/eng-asv.usfx.xml

Then the tagged originals (multiple source files per translation):

  cargo run --release -- ingest --format tagnt --code GRC --name "Greek NT (TAGNT)" \
      --license "CC BY 4.0 STEPBible" data/tagnt-Mat-Jhn.txt data/tagnt-Act-Rev.txt

  cargo run --release -- ingest --format tahot --code HEB --name "Hebrew OT (TAHOT)" \
      --license "CC BY 4.0 STEPBible" \
      data/tahot-Gen-Deu.txt data/tahot-Jos-Est.txt data/tahot-Job-Sng.txt data/tahot-Isa-Mal.txt

And the lexicons (both files in one call):

  cargo run --release -- ingest-lexicon data/tbesg.txt data/tbesh.txt

Fonts are already staged in data/fonts; the GUI picks them up from there.
MSG
