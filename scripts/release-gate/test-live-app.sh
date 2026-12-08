#!/bin/bash
set -euo pipefail

root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
work=$(mktemp -d)
pid=
port=
cleanup() {
    if [[ -n $pid ]]; then kill "$pid" 2>/dev/null || true; wait "$pid" 2>/dev/null || true; fi
    rm -rf -- "$work"
}
trap cleanup EXIT
mkdir -p "$work"/{dist/assets,live/assets,scratch}
printf "%s\n" "<script src='/assets/index-next.js?v=1&amp;edition=current'></script><link href=\"/assets/index-next.css?v=1\">" > "$work/dist/index.html"
printf 'next javascript\n' > "$work/dist/assets/index-next.js"
printf 'next css\n' > "$work/dist/assets/index-next.css"
cp -a "$work/dist/." "$work/live"
for route in campaigns monitoring credentials; do
    cp "$work/dist/index.html" "$work/live/$route"
done
python3 - "$work" <<'PY' &
from functools import partial
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from sys import argv

work = Path(argv[1])
class Handler(SimpleHTTPRequestHandler):
    def do_GET(self):
        if self.path.startswith('/assets/index-next.js') and self.path != '/assets/index-next.js?v=1&edition=current':
            self.send_response(200)
            self.end_headers()
            self.wfile.write(b'wrong edition')
            return
        super().do_GET()

with ThreadingHTTPServer(('127.0.0.1', 0), partial(Handler, directory=work / 'live')) as server:
    (work / 'port').write_text(str(server.server_port))
    server.serve_forever()
PY
pid=$!
for (( attempt=0; attempt<50 && ! ${#port}; attempt++ )); do
    if [[ -s $work/port ]]; then port=$(cat "$work/port"); else sleep .1; fi
done
verify() { bash "$root/verify-live-app.sh" "http://127.0.0.1:${port:?}" "$work/dist" "$work/scratch"; }
verify
printf '<script src="/assets/index-old.js"></script>\n' > "$work/live/monitoring"
if verify; then printf 'Stale live route passed\n' >&2; exit 1; fi
cp "$work/dist/index.html" "$work/live/monitoring"
printf 'old javascript\n' > "$work/live/assets/index-next.js"
if verify; then printf 'Stale live asset passed\n' >&2; exit 1; fi
cp "$work/dist/assets/index-next.js" "$work/live/assets/index-next.js"
rm "$work/live/assets/index-next.css"
if verify; then printf 'Missing live asset passed\n' >&2; exit 1; fi
printf 'Live app synthetic controls passed\n'
