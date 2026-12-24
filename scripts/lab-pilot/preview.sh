set -eu

get() {
  {
    printf 'GET %s HTTP/1.0\r\nHost: 127.0.0.1:%s\r\nConnection: close\r\n' "$2" "$1"
    if [ -n "$3" ]; then printf 'Authorization: Bearer %s\r\n' "$3"; fi
    printf '\r\n'
    sleep 0.25
  } | nc -n -w 4 -W 9 127.0.0.1 "$1" | tr -d '\r'
}

exchange() {
  {
    printf 'POST /token HTTP/1.0\r\nHost: 127.0.0.1:%s\r\nContent-Type: application/x-www-form-urlencoded\r\nConnection: close\r\n' "$provider"
    printf 'Content-Length: %s\r\n\r\n%s' "${#body}" "$body"
    sleep 0.25
  } | nc -n -w 4 -W 9 127.0.0.1 "$provider" | tr -d '\r'
}

status() { printf '%s\n' "$1" | head -1 | cut -d' ' -f2; }
payload() { printf '%s\n' "$1" | tail -1; }

[ "$(status "$(get "$provider" /health "")")" = 204 ]
[ "$(status "$(get "$service" /session "")")" = 401 ]
echo ready

verifier=$(head -c 32 /dev/urandom | base64 | tr '/+' '_-' | tr -d '=\n')
challenge=$(printf '%s' "$verifier" | sha256sum | cut -d' ' -f1 | xxd -r -p | base64 | tr '/+' '_-' | tr -d '=\n')
reg="client_id=$client&redirect_uri=http%3A%2F%2F127.0.0.1%3A$cb%2Fcallback"
r=$(get "$provider" "/authorize?$reg&response_type=code&state=$state&scope=lab.preview&code_challenge_method=S256&code_challenge=$challenge" "")
[ "$(status "$r")" = 302 ]
url=$(printf '%s\n' "$r" | sed -n 's/^Location: //p')
code=$(printf '%s\n' "$url" | sed -n 's/.*?code=\([A-Za-z0-9_-]*\)&state=.*/\1/p')
[ "${#code}" = 43 ]
[ "$url" = "http://127.0.0.1:$cb/callback?code=$code&state=$state" ]
[ "$(status "$(get "$cb" "/callback?code=$code&state=$state" "")")" = 204 ]
body="$reg&grant_type=authorization_code&code=$code&code_verifier=$verifier"
r=$(exchange)
[ "$(status "$r")" = 200 ]
token=$(payload "$r" | sed -n 's/.*"access_token":"\([A-Za-z0-9_-]*\)".*/\1/p')
[ "${#token}" = 43 ]
r=$(exchange)
[ "$(status "$r")" = 400 ]
[ "$(payload "$r")" = '{"error":"invalid_grant"}' ]
unset verifier code body url
r=$(get "$provider" /userinfo "$token")
[ "$(status "$r")" = 200 ]
payload "$r" | grep -Eq '^\{"sub":"[0-9a-f-]{36}"\}$'
echo identity

r=$(get "$service" /session "$token")
[ "$(status "$r")" = 200 ]
id=$(payload "$r" | cut -d, -f1)
[ "${#id}" = 36 ]
[ "$(payload "$r")" = "$id,ok" ]
[ "$(status "$(get "$cb" /lookup "")")" = 204 ]
r=$(get "$service" "/catalog/$id" "$token")
[ "$(status "$r")" = 200 ]
[ "$(payload "$r")" = '042 / 100' ]
echo catalog

[ "$(status "$(get "$cb" /preview "")")" = 204 ]
[ "$(status "$(get "$service" "/payment/$id" "")")" = 401 ]
r=$(get "$service" "/payment/$id" "$token")
[ "$(status "$r")" = 200 ]
[ "$(payload "$r")" = ok ]
echo payment
