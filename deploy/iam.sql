BEGIN;
CREATE SCHEMA IF NOT EXISTS collect;
REVOKE ALL ON SCHEMA collect FROM PUBLIC;
CREATE OR REPLACE FUNCTION collect.admin(who text) RETURNS boolean
LANGUAGE sql STABLE SECURITY DEFINER SET search_path=pg_catalog AS $$
 SELECT EXISTS (
  SELECT 1 FROM public.identity_links l JOIN public.platform_admins a USING(issuer,subject)
  JOIN public.principals p ON p.id=l.principal_id
  WHERE l.issuer='https://iam.shitpool.click/identity/realms/maggot-iam'
    AND l.subject=who AND p.enabled AND p.kind='user'
 );
$$;
REVOKE ALL ON FUNCTION collect.admin(text) FROM PUBLIC;
GRANT USAGE ON SCHEMA collect TO collect_read;
GRANT EXECUTE ON FUNCTION collect.admin(text) TO collect_read;
COMMIT;
