BEGIN;
CREATE SCHEMA IF NOT EXISTS collect;
REVOKE ALL ON SCHEMA collect FROM PUBLIC;
CREATE OR REPLACE FUNCTION collect.session(who text,session_id text)
RETURNS TABLE(username text, strong bool)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path=pg_catalog AS $$
 SELECT u.username,s.acr='2'
 FROM public.native_sessions s JOIN public.native_users u USING(sub)
 WHERE s.sub=who AND s.sid::text=session_id AND u.enabled
 AND s.deadline>extract(epoch FROM now());
$$;
REVOKE ALL ON FUNCTION collect.session(text,text) FROM PUBLIC;
GRANT USAGE ON SCHEMA collect TO collect_read;
GRANT EXECUTE ON FUNCTION collect.session(text,text) TO collect_read;
COMMIT;
