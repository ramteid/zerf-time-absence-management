-- Zerf's own database account, with only the rights the app needs.
--
-- The superuser that creates the database (ZERF_POSTGRES_USER) may do anything
-- in PostgreSQL, including reading files and running programs on the database
-- server. The app used to connect with it, so a hole in the app could have
-- reached all of that. The app now connects with the account set up here: it
-- owns Zerf's tables and may change them and their structure (the app runs
-- the migrations), and nothing more.
--
-- Run as the superuser, connected to Zerf's database:
--   * on every start, by the one-shot `db-setup` service (docker compose), and
--   * after a restore, by scripts/restore.sh, because pg_restore --no-owner
--     leaves every restored object owned by the superuser.
-- Safe to repeat: every step checks or re-asserts its result.
--
-- The account's name and password come from the environment variables
-- ZERF_APP_DB_USER and ZERF_APP_DB_PASSWORD, never from the command line,
-- where every user of the host could read them in the process list.

\set ON_ERROR_STOP on

\getenv app_user ZERF_APP_DB_USER
\getenv app_password ZERF_APP_DB_PASSWORD
\if :{?app_user}
\else
    DO $$ BEGIN RAISE EXCEPTION 'ZERF_APP_DB_USER is not set.'; END $$;
\endif
\if :{?app_password}
\else
    DO $$ BEGIN RAISE EXCEPTION 'ZERF_APP_DB_PASSWORD is not set.'; END $$;
\endif

-- The DO blocks below cannot see psql variables, so the name travels as a
-- custom setting of this session.
SELECT set_config('zerf.app_user', :'app_user', false);

DO $$
BEGIN
    IF current_setting('zerf.app_user') = '' THEN
        RAISE EXCEPTION 'No name was given for the app''s database account.';
    END IF;
    -- Turning the superuser itself into the restricted account would lock
    -- everybody out of administering the database.
    IF current_setting('zerf.app_user') = current_user THEN
        RAISE EXCEPTION 'The app''s database account must differ from the superuser %.',
            current_user;
    END IF;
END
$$;

SELECT format('CREATE ROLE %I LOGIN', :'app_user')
WHERE NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = :'app_user')
\gexec

-- The next statement carries the password in plain text. Keep it out of the
-- server log for this session: an operator may have switched statement logging
-- on, and a failing statement is logged with its text by default.
SET log_statement = 'none';
SET log_min_duration_statement = -1;
SET log_min_error_statement = 'panic';

-- Re-asserted on every run, so the account can never have gained more rights
-- and always has the password from .env.
ALTER ROLE :"app_user" WITH LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE
    NOREPLICATION NOBYPASSRLS PASSWORD :'app_password';

SELECT format('GRANT CONNECT, TEMPORARY ON DATABASE %I TO %I', current_database(), :'app_user')
\gexec
-- The app creates its tables in schema public (migrations).
GRANT USAGE, CREATE ON SCHEMA public TO :"app_user";

-- Hand every object of schema public to the account, except those that belong
-- to an extension (pg_tde installs its functions there; they stay with the
-- superuser). Owning a table is what lets the app read, change and alter it.
DO $$
DECLARE
    app_user text := current_setting('zerf.app_user');
    obj record;
BEGIN
    -- Tables first: handing over a table also hands over its indexes and the
    -- sequences behind its serial and identity columns.
    FOR obj IN
        SELECT c.oid, c.oid::regclass AS name, c.relkind
        FROM pg_class c
        JOIN pg_namespace n ON n.oid = c.relnamespace
        WHERE n.nspname = 'public'
          AND c.relkind IN ('r', 'p', 'v', 'm', 'f', 'S')
          AND pg_get_userbyid(c.relowner) <> app_user
          AND NOT EXISTS (
              SELECT 1 FROM pg_depend d
              WHERE d.classid = 'pg_class'::regclass AND d.objid = c.oid AND d.deptype = 'e'
          )
        ORDER BY c.relkind = 'S', c.relname
    LOOP
        -- A sequence that belongs to a table column has moved with its table
        -- already, and PostgreSQL refuses to move it on its own.
        CONTINUE WHEN obj.relkind = 'S' AND EXISTS (
            SELECT 1 FROM pg_class c
            WHERE c.oid = obj.oid AND pg_get_userbyid(c.relowner) = app_user
        );
        EXECUTE format(
            'ALTER %s %s OWNER TO %I',
            CASE obj.relkind
                WHEN 'v' THEN 'VIEW'
                WHEN 'm' THEN 'MATERIALIZED VIEW'
                WHEN 'f' THEN 'FOREIGN TABLE'
                WHEN 'S' THEN 'SEQUENCE'
                ELSE 'TABLE'
            END,
            obj.name,
            app_user
        );
    END LOOP;

    FOR obj IN
        SELECT p.oid::regprocedure AS name, p.prokind
        FROM pg_proc p
        JOIN pg_namespace n ON n.oid = p.pronamespace
        WHERE n.nspname = 'public'
          AND pg_get_userbyid(p.proowner) <> app_user
          AND NOT EXISTS (
              SELECT 1 FROM pg_depend d
              WHERE d.classid = 'pg_proc'::regclass AND d.objid = p.oid AND d.deptype = 'e'
          )
    LOOP
        EXECUTE format(
            'ALTER %s %s OWNER TO %I',
            CASE obj.prokind WHEN 'p' THEN 'PROCEDURE' WHEN 'a' THEN 'AGGREGATE' ELSE 'FUNCTION' END,
            obj.name,
            app_user
        );
    END LOOP;

    -- Types of their own (enums, domains, ranges, standalone composite types).
    -- A table's row type and every array type move with their owner object.
    FOR obj IN
        SELECT t.oid::regtype AS name, t.typtype
        FROM pg_type t
        JOIN pg_namespace n ON n.oid = t.typnamespace
        LEFT JOIN pg_class c ON c.oid = t.typrelid
        WHERE n.nspname = 'public'
          AND (t.typtype IN ('e', 'd', 'r') OR (t.typtype = 'c' AND c.relkind = 'c'))
          AND pg_get_userbyid(t.typowner) <> app_user
          AND NOT EXISTS (
              SELECT 1 FROM pg_depend d
              WHERE d.classid = 'pg_type'::regclass AND d.objid = t.oid AND d.deptype = 'e'
          )
    LOOP
        EXECUTE format(
            'ALTER %s %s OWNER TO %I',
            CASE obj.typtype WHEN 'd' THEN 'DOMAIN' ELSE 'TYPE' END,
            obj.name,
            app_user
        );
    END LOOP;
END
$$;
