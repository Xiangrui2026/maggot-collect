-- Run in an empty, disposable PostgreSQL database only.
CREATE ROLE collect_read;
CREATE TABLE principals(id int,kind text,enabled boolean);
CREATE TABLE identity_links(principal_id int,issuer text,subject text);
CREATE TABLE platform_admins(issuer text,subject text);
CREATE TABLE native_users(sub text,username text,enabled bool);
CREATE TABLE native_sessions(sub text,sid uuid,acr text,deadline bigint);
INSERT INTO principals VALUES (1,'user',true);
INSERT INTO identity_links VALUES(1,'https://iam.shitpool.click/identity/realms/maggot-iam','example');
INSERT INTO platform_admins SELECT issuer,subject FROM identity_links;
INSERT INTO native_users VALUES('example','iam-admin',true);
INSERT INTO native_sessions VALUES('example','00000000-0000-0000-0000-000000000000','2',extract(epoch from now())+900);
\ir iam.sql
\ir identity.sql
DO $$
BEGIN
 ASSERT collect.admin('example') AND NOT collect.admin('unknown');
 UPDATE principals SET enabled=false;
 ASSERT NOT collect.admin('example');
 ASSERT EXISTS(SELECT 1 FROM collect.session('example','00000000-0000-0000-0000-000000000000') WHERE strong);
 UPDATE native_sessions SET acr='1';
 ASSERT NOT EXISTS(SELECT 1 FROM collect.session('example','00000000-0000-0000-0000-000000000000') WHERE strong);
 UPDATE native_sessions SET deadline=0;
 ASSERT NOT EXISTS(SELECT 1 FROM collect.session('example','00000000-0000-0000-0000-000000000000'));
 ASSERT NOT has_table_privilege('collect_read','native_users','SELECT');
 ASSERT NOT has_table_privilege('collect_read','platform_admins','SELECT');
END;
$$;
