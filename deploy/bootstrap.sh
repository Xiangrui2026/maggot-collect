#!/bin/bash
# One-time setup on a host with Maggot IAM native identity.
set -euo pipefail
umask 077
cd /opt/maggot-collect
exec 9>bootstrap.lock
flock -n 9
db() { docker exec -i maggot-iam-postgres-1 psql -XqAt -v ON_ERROR_STOP=1 -U maggot_postgres -d "$1"; }
admin=$(db native_identity <<<"select sub from native_users where enabled and username='iam-admin'")
[[ $admin =~ ^[a-zA-Z0-9_-]{1,128}$ ]]
issuer=https://iam.shitpool.click/identity/realms/maggot-iam
test "$(db maggot_iam <<<"select count(*) from platform_admins where issuer='$issuer' and subject='$admin'")" = 1
test -f /opt/maggot-iam/native/config/clients.json
if [[ ! -s service.env ]]; then
 for path in iam.sql identity.sql; do test -s "$path"; done
 test "$(db maggot_iam <<<"select count(*) from pg_roles where rolname='collect_read'")" = 0
 test "$(db maggot_iam <<<"select count(*) from applications where id='collect'")" = 0
 pass=$(openssl rand -hex 32)
 cat > service.env.new <<EOF
IAM_DB=postgres://collect_read:$pass@maggot-iam-postgres-1/maggot_iam?sslmode=disable
IDENTITY_DB=postgres://collect_read:$pass@maggot-iam-postgres-1/native_identity?sslmode=disable
OIDC_SECRET=$(openssl rand -hex 32)
COLLECT_MASTER=$(openssl rand -base64 32)
COLLECT_DATA=/data
COLLECT_WEB=/web
COLLECT_QUOTA_BYTES=2147483648
EOF
 mv service.env.new service.env
fi
if [[ ! -f initialized ]]; then
 pass=$(sed -n 's|^IAM_DB=postgres://collect_read:\([0-9a-f]*\)@.*|\1|p' service.env)
 [[ $pass =~ ^[0-9a-f]{64}$ ]]
 if [[ $(db maggot_iam <<<"select count(*) from pg_roles where rolname='collect_read'") = 0 ]]; then
  db maggot_iam <<SQL
BEGIN;
CREATE ROLE collect_read LOGIN PASSWORD '$pass' CONNECTION LIMIT 8;
ALTER ROLE collect_read SET statement_timeout = '3s';
GRANT CONNECT ON DATABASE maggot_iam,native_identity TO collect_read;
INSERT INTO applications(id,name) VALUES ('collect','Maggot Collect');
INSERT INTO scope_types VALUES ('collect','application'),('collect','organization');
INSERT INTO audit_events(actor_issuer,actor_subject,action,details)
 VALUES ('local:deployment','maggot-collect','register_application','{"appId":"collect","name":"Maggot Collect"}'::jsonb);
COMMIT;
SQL
 fi
 db maggot_iam < iam.sql
 db native_identity < identity.sql
 test "$(db maggot_iam <<<"SELECT collect.admin('$admin')")" = t
 touch initialized
 echo 'Collect IAM permissions ready.'
fi
install -d -m 0700 -o 10001 -g 10001 data data/objects
bash oidc.sh
