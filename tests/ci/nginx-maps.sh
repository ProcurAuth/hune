#!/bin/sh
# SPDX-License-Identifier: MIT OR Apache-2.0
# I11 (16.13, 15.17, 12.6a): nginx loads the maps that the importer writes and the location /grafana/ of 15.17.
# Use: tests/ci/nginx-maps.sh [--local]
#   It runs the nginx image of tests/images.lock with no network. First `nginx -t`, then requests through the
#   loopback of the container. A second server of the same nginx is the fake Hune: it answers the path that it
#   gets. The maps are the golden file tests/golden/import/nginx.map. The run takes a few seconds.
#   --local skips the step, because it needs Docker.
set -eu
. "$(dirname "$0")/ci-lib.sh"
ci_init "$@"

if [ "$LOCAL" -eq 1 ]; then
    echo "nginx-maps: skipped (needs Docker; --local given)"
    exit 0
fi
image=$(ci_lock_ref nginx)
work=$ROOT/target/ci-nginx-maps-$RUN_ID
name=hune-nginx-maps-$RUN_ID
rm -rf "$work"
mkdir -p "$work"
trap 'docker rm -f "$name" >/dev/null 2>&1 || true; rm -rf "$work"' EXIT INT TERM
cp tests/golden/import/nginx.map "$work/hune-maps.conf"
cat >"$work/nginx.conf" <<'EOF'
daemon off;
pid /tmp/nginx.pid;
error_log stderr warn;
events {
    worker_connections 64;
}
http {
    access_log off;
    client_body_temp_path /tmp/client_body;
    proxy_temp_path /tmp/proxy;
    fastcgi_temp_path /tmp/fastcgi;
    uwsgi_temp_path /tmp/uwsgi;
    scgi_temp_path /tmp/scgi;

    # The maps of the importer, with no prefix (15.17).
    include /work/hune-maps.conf;

    # The maps of the operator: the prefix of Grafana, written once (15.17).
    map $uri $hune_grafana_uid {
        default "";
        "~^/grafana/d/([A-Za-z0-9_-]+)(/[^?]*)?$" $1;
    }
    map $uri $hune_grafana_short {
        default "";
        "~^/grafana/goto/([A-Za-z0-9_-]+)$" $1;
    }

    upstream hune {
        server 127.0.0.1:8081;
    }

    # The fake Hune: it answers the path that it gets, after the proxy removed the prefix.
    server {
        listen 127.0.0.1:8081;
        location / {
            default_type text/plain;
            return 200 "hune $request_uri\n";
        }
    }

    server {
        listen 127.0.0.1:8080;

        location = /auth/verify {
            internal;
            return 204;
        }

        # The same Hune under two prefixes (12.6a).
        location /hune/ {
            auth_request /auth/verify;
            proxy_pass   http://hune/;
            proxy_set_header Host $host;
        }

        location /grafana/ {
            if ($hune_new_uid != "")      { return 301 /grafana/d/$hune_new_uid$is_args$args; }
            if ($hune_short_target != "") { return 302 /grafana/$hune_short_target; }
            auth_request /auth/verify;
            proxy_pass   http://hune/;
            proxy_set_header Host $host;
        }
    }
}
EOF

echo "== nginx -t"
docker run --rm --network none -v "$work:/work:ro" --entrypoint nginx "$image" -t -c /work/nginx.conf

echo "== requests"
docker run -d --name "$name" --network none -v "$work:/work:ro" --entrypoint nginx "$image" -c /work/nginx.conf >/dev/null
# get PATH : print "<status> <Location>" for one request, with no redirect followed, and the body after a 200.
get() {
    # shellcheck disable=SC2016 # the inner shell expands $1 and $code
    docker exec "$name" sh -c 'code=$(curl -s -g -o /tmp/body -w "%{http_code} %{redirect_url}" "$1") || exit 1
        case $code in 200*) printf "%s %s" "$code" "$(cat /tmp/body)" ;; *) printf "%s" "$code" ;; esac' sh "http://127.0.0.1:8080$1"
}
tries=0
until docker exec "$name" curl -s -o /dev/null http://127.0.0.1:8080/hune/ 2>/dev/null; do
    tries=$((tries + 1))
    [ "$tries" -lt 50 ] || ci_die "nginx did not start"
    sleep 0.2
done
fails=0
# expect PATH WANT : the answer of PATH must equal WANT.
expect() {
    got=$(get "$1" | tr -d '\n')
    if [ "$got" = "$2" ]; then
        echo "ok   $1 -> $got"
    else
        echo "FAIL $1 -> $got (expected $2)"
        fails=$((fails + 1))
    fi
}
base=http://127.0.0.1:8080
# A uid that the importer changed: 301 to the new uid under /grafana/, with the query.
expect "/grafana/d/Mixed_Case_Uid/old-slug?from=now-7d&orgId=1" "301 $base/grafana/d/mixed-case-uid?from=now-7d&orgId=1"
expect "/grafana/d/Prod_Main" "301 $base/grafana/d/g-301f976e365b83e3"
# The keys compare the case: the uid mixed_case_uid is not the changed uid Mixed_Case_Uid, so it reaches Hune.
expect "/grafana/d/mixed_case_uid/x" "200  hune /d/mixed_case_uid/x"
expect "/grafana/d/MIXED_CASE_UID" "200  hune /d/MIXED_CASE_UID"
# A uid that the importer kept: Hune gets the path with no prefix, and no redirect.
expect "/grafana/d/monitor/node-monitor?from=now-1h" "200  hune /d/monitor/node-monitor?from=now-1h"
# A short link: 302 to its target under /grafana/. A short link with no line reaches Hune (the 404 page).
expect "/grafana/goto/xYz12AB" "302 $base/grafana/d/monitor/node-monitor?orgId=1&from=now-7d&to=now&var-node=%24__all"
expect "/grafana/goto/Qw9-erT" "302 $base/grafana/d/mixed-case-uid"
expect "/grafana/goto/Lm0pqRs" "200  hune /goto/Lm0pqRs"
# The target of a redirect gets no second redirect: a value of the map obeys the uid rule, a key does not.
expect "/grafana/d/mixed-case-uid" "200  hune /d/mixed-case-uid"
# The prefix /hune/ leads to the same Hune, and the address with no final / gets 301 (12.6a rule 1).
expect "/hune/d/monitor" "200  hune /d/monitor"
expect "/hune" "301 $base/hune/"
[ "$fails" -eq 0 ] || ci_die "nginx-maps: $fails requests failed"
echo "nginx-maps: ok"
