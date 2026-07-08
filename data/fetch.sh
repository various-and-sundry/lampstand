#!/bin/sh
# Fetch public-domain source texts into ./data.
# Run from the repo root: sh data/fetch.sh
set -eu
cd "$(dirname "$0")"

fetch() {
    [ -f "$2" ] && { echo "have $2"; return; }
    echo "fetching $2 ..."
    curl -fsSL -o "$2" "$1"
}

# World English Bible (public domain, modern English) — USFX from open-bibles
fetch "https://raw.githubusercontent.com/seven1m/open-bibles/master/eng-web.usfx.xml" eng-web.usfx.xml

# King James Version (public domain) — OSIS (clean footnote markup)
fetch "https://raw.githubusercontent.com/seven1m/open-bibles/master/eng-kjv.osis.xml" eng-kjv.osis.xml

# American Standard Version (public domain) — also USFX, optional
fetch "https://raw.githubusercontent.com/seven1m/open-bibles/master/eng-asv.usfx.xml" eng-asv.usfx.xml || true

echo "done. Now ingest:"
echo '  cargo run --release -- ingest --format usfx          --code WEB --name "World English Bible"    data/eng-web.usfx.xml'
echo '  cargo run --release -- ingest --format osis          --code KJV --name "King James Version"     data/eng-kjv.osis.xml'
echo '  cargo run --release -- ingest --format usfx          --code ASV --name "American Standard Version" data/eng-asv.usfx.xml'
