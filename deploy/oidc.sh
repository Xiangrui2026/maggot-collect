#!/bin/bash
set -euo pipefail
umask 077
cd /opt/maggot-collect
file=/opt/maggot-iam/native/config/clients.json
hash=$(sed -n 's/^OIDC_SECRET=//p' service.env | tr -d '\n' | openssl dgst -sha256 -binary | openssl base64 -A | tr '+/' '-_' | tr -d '=')
callback=https://collect.shitpool.click/api/callback
if jq -e '.collect' "$file" >/dev/null; then
 jq -e --arg h "$hash" --arg r "$callback" '.collect.secret_hash==$h and .collect.redirects==[$r]' "$file" >/dev/null
 exit 0
fi
cp -p "$file" clients.before-collect
jq --arg h "$hash" --arg r "$callback" '.collect={"secret_hash":$h,"redirects":[$r]}' "$file" > "$file.collect"
chown --reference="$file" "$file.collect"
chmod --reference="$file" "$file.collect"
cmp -s "$file" clients.before-collect
mv "$file.collect" "$file"
container=maggot-native-identity-1
if docker restart --timeout 5 "$container" && curl -fsS --retry 8 --retry-all-errors --retry-delay 2 --max-time 6 'https://iam.shitpool.click/identity/realms/maggot-iam/.well-known/openid-configuration' | jq -e '.issuer=="https://iam.shitpool.click/identity/realms/maggot-iam"' >/dev/null; then
 echo "Collect OIDC ready"
else
 cp -p clients.before-collect "$file"
 docker restart "$container"
 exit 1
fi
