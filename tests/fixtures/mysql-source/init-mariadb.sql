-- Accounts of the fixture of the job `mysqlsource` on MariaDB (16.9d, 8e.14). apply.sh replaces each @NAME@ with a
-- password of the run. The file holds no password. Run as root through the socket: only this account can grant PROXY.
-- The plugin auth_mysql_sha2 (the name caching_sha2_password) is installed by apply.sh: its first INSTALL closes
-- the connection. The plugin auth_ed25519 is not loaded by default.
SET SESSION sql_mode = '';

INSTALL SONAME 'auth_ed25519';

DROP ROLE IF EXISTS r_write;
CREATE ROLE r_write;
GRANT INSERT ON shop.* TO r_write;

-- The account of 8e.14.
CREATE USER 'hune_ro'@'%' IDENTIFIED VIA mysql_native_password USING PASSWORD('@RO_PASSWORD@')
    REQUIRE SSL WITH MAX_USER_CONNECTIONS 18 MAX_STATEMENT_TIME 60;
GRANT SELECT ON shop.* TO 'hune_ro'@'%';

-- The same account with the plugin caching_sha2_password (MY09).
CREATE USER 'hune_sha2'@'%' IDENTIFIED VIA caching_sha2_password USING PASSWORD('@PLUGIN_PASSWORD@') REQUIRE SSL;
GRANT SELECT ON shop.* TO 'hune_sha2'@'%';

-- The account that needs no TLS, for tls_mode = "disable" on the loopback interface (MY10).
CREATE USER 'hune_nossl'@'%' IDENTIFIED VIA mysql_native_password USING PASSWORD('@PLUGIN_PASSWORD@');
GRANT SELECT ON shop.* TO 'hune_nossl'@'%';

-- Accounts that M1 accepts: a grant on one table, and a grant on two columns.
CREATE USER 'hune_tbl'@'%' IDENTIFIED VIA mysql_native_password USING PASSWORD('@RO_PASSWORD@') REQUIRE SSL;
GRANT SELECT ON shop.orders TO 'hune_tbl'@'%';
CREATE USER 'hune_col'@'%' IDENTIFIED VIA mysql_native_password USING PASSWORD('@RO_PASSWORD@') REQUIRE SSL;
GRANT SELECT (id, customer) ON shop.orders TO 'hune_col'@'%';

-- The account of another plugin that the key `auth_plugin` refuses (MY09).
CREATE USER 'hune_ed'@'%' IDENTIFIED VIA ed25519 USING PASSWORD('@PLUGIN_PASSWORD@') REQUIRE SSL;
GRANT SELECT ON shop.* TO 'hune_ed'@'%';

-- Deviant accounts: each one breaks one rule of 8e.14. All have the plugin of hune_ro and SELECT on shop.* or more.
CREATE USER 'hune_bad_selectall'@'%' IDENTIFIED VIA mysql_native_password USING PASSWORD('@BAD_PASSWORD@') REQUIRE SSL;
GRANT SELECT ON *.* TO 'hune_bad_selectall'@'%';
CREATE USER 'hune_bad_insert'@'%' IDENTIFIED VIA mysql_native_password USING PASSWORD('@BAD_PASSWORD@') REQUIRE SSL;
GRANT SELECT, INSERT ON shop.* TO 'hune_bad_insert'@'%';
CREATE USER 'hune_bad_exec'@'%' IDENTIFIED VIA mysql_native_password USING PASSWORD('@BAD_PASSWORD@') REQUIRE SSL;
GRANT SELECT, EXECUTE ON shop.* TO 'hune_bad_exec'@'%';
CREATE USER 'hune_bad_file'@'%' IDENTIFIED VIA mysql_native_password USING PASSWORD('@BAD_PASSWORD@') REQUIRE SSL;
GRANT FILE ON *.* TO 'hune_bad_file'@'%';
GRANT SELECT ON shop.* TO 'hune_bad_file'@'%';
CREATE USER 'hune_bad_grantopt'@'%' IDENTIFIED VIA mysql_native_password USING PASSWORD('@BAD_PASSWORD@') REQUIRE SSL;
GRANT SELECT ON shop.* TO 'hune_bad_grantopt'@'%' WITH GRANT OPTION;
CREATE USER 'hune_bad_role'@'%' IDENTIFIED VIA mysql_native_password USING PASSWORD('@BAD_PASSWORD@') REQUIRE SSL;
GRANT SELECT ON shop.* TO 'hune_bad_role'@'%';
GRANT r_write TO 'hune_bad_role'@'%';
SET DEFAULT ROLE r_write FOR 'hune_bad_role'@'%';
CREATE USER 'hune_bad_role_nodef'@'%' IDENTIFIED VIA mysql_native_password USING PASSWORD('@BAD_PASSWORD@') REQUIRE SSL;
GRANT SELECT ON shop.* TO 'hune_bad_role_nodef'@'%';
GRANT r_write TO 'hune_bad_role_nodef'@'%';
CREATE USER 'hune_bad_mysqldb'@'%' IDENTIFIED VIA mysql_native_password USING PASSWORD('@BAD_PASSWORD@') REQUIRE SSL;
GRANT SELECT ON shop.* TO 'hune_bad_mysqldb'@'%';
-- The grant on shop lets the login with the database shop pass, so the check M1 finds the grant on mysql.
GRANT SELECT ON mysql.* TO 'hune_bad_mysqldb'@'%';
CREATE USER 'hune_bad_proxy'@'%' IDENTIFIED VIA mysql_native_password USING PASSWORD('@BAD_PASSWORD@') REQUIRE SSL;
GRANT SELECT ON shop.* TO 'hune_bad_proxy'@'%';
GRANT PROXY ON 'hune_ro'@'%' TO 'hune_bad_proxy'@'%';
CREATE USER 'hune_bad_process'@'%' IDENTIFIED VIA mysql_native_password USING PASSWORD('@BAD_PASSWORD@') REQUIRE SSL;
GRANT PROCESS ON *.* TO 'hune_bad_process'@'%';
GRANT SELECT ON shop.* TO 'hune_bad_process'@'%';
CREATE USER 'hune_bad_dynamic'@'%' IDENTIFIED VIA mysql_native_password USING PASSWORD('@BAD_PASSWORD@') REQUIRE SSL;
GRANT CONNECTION ADMIN ON *.* TO 'hune_bad_dynamic'@'%';
GRANT SELECT ON shop.* TO 'hune_bad_dynamic'@'%';
CREATE USER 'hune_bad_tmp'@'%' IDENTIFIED VIA mysql_native_password USING PASSWORD('@BAD_PASSWORD@') REQUIRE SSL;
GRANT SELECT, CREATE TEMPORARY TABLES ON shop.* TO 'hune_bad_tmp'@'%';
CREATE USER 'hune_bad_wild'@'%' IDENTIFIED VIA mysql_native_password USING PASSWORD('@BAD_PASSWORD@') REQUIRE SSL;
GRANT SELECT ON shop.* TO 'hune_bad_wild'@'%';
-- In a grant on a database, `_` is a wildcard: `my_ql` matches `mysql` (M1 refuses it, 8e.13).
GRANT SELECT ON `my_ql`.* TO 'hune_bad_wild'@'%';

FLUSH PRIVILEGES;
