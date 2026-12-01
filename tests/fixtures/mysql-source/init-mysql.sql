-- Accounts of the fixture of the job `mysqlsource` on MySQL (16.9d, 8e.14). apply.sh replaces each @NAME@ with a
-- password of the run. The file holds no password. Run as root through the socket: only this account can grant PROXY.
-- MySQL 8.4 and later have no mysql_native_password by default, so no account uses it here.
SET SESSION sql_mode = '';

DROP ROLE IF EXISTS r_write;
CREATE ROLE r_write;
GRANT INSERT ON shop.* TO r_write;

-- The account of 8e.14.
CREATE USER 'hune_ro'@'%' IDENTIFIED WITH caching_sha2_password BY '@RO_PASSWORD@' REQUIRE SSL WITH MAX_USER_CONNECTIONS 18;
GRANT SELECT ON shop.* TO 'hune_ro'@'%';

-- Accounts that M1 accepts: a grant on one table, and a grant on two columns.
CREATE USER 'hune_tbl'@'%' IDENTIFIED WITH caching_sha2_password BY '@RO_PASSWORD@' REQUIRE SSL;
GRANT SELECT ON shop.orders TO 'hune_tbl'@'%';
CREATE USER 'hune_col'@'%' IDENTIFIED WITH caching_sha2_password BY '@RO_PASSWORD@' REQUIRE SSL;
GRANT SELECT (id, customer) ON shop.orders TO 'hune_col'@'%';

-- The account of another plugin that the key `auth_plugin` refuses (MY09).
CREATE USER 'hune_sha256'@'%' IDENTIFIED WITH sha256_password BY '@PLUGIN_PASSWORD@' REQUIRE SSL;
GRANT SELECT ON shop.* TO 'hune_sha256'@'%';

-- Deviant accounts: each one breaks one rule of 8e.14. All have the plugin of hune_ro and SELECT on shop.* or more.
CREATE USER 'hune_bad_selectall'@'%' IDENTIFIED WITH caching_sha2_password BY '@BAD_PASSWORD@' REQUIRE SSL;
GRANT SELECT ON *.* TO 'hune_bad_selectall'@'%';
CREATE USER 'hune_bad_insert'@'%' IDENTIFIED WITH caching_sha2_password BY '@BAD_PASSWORD@' REQUIRE SSL;
GRANT SELECT, INSERT ON shop.* TO 'hune_bad_insert'@'%';
CREATE USER 'hune_bad_exec'@'%' IDENTIFIED WITH caching_sha2_password BY '@BAD_PASSWORD@' REQUIRE SSL;
GRANT SELECT, EXECUTE ON shop.* TO 'hune_bad_exec'@'%';
CREATE USER 'hune_bad_file'@'%' IDENTIFIED WITH caching_sha2_password BY '@BAD_PASSWORD@' REQUIRE SSL;
GRANT FILE ON *.* TO 'hune_bad_file'@'%';
GRANT SELECT ON shop.* TO 'hune_bad_file'@'%';
CREATE USER 'hune_bad_grantopt'@'%' IDENTIFIED WITH caching_sha2_password BY '@BAD_PASSWORD@' REQUIRE SSL;
GRANT SELECT ON shop.* TO 'hune_bad_grantopt'@'%' WITH GRANT OPTION;
CREATE USER 'hune_bad_role'@'%' IDENTIFIED WITH caching_sha2_password BY '@BAD_PASSWORD@' REQUIRE SSL;
GRANT SELECT ON shop.* TO 'hune_bad_role'@'%';
GRANT r_write TO 'hune_bad_role'@'%';
SET DEFAULT ROLE r_write TO 'hune_bad_role'@'%';
CREATE USER 'hune_bad_role_nodef'@'%' IDENTIFIED WITH caching_sha2_password BY '@BAD_PASSWORD@' REQUIRE SSL;
GRANT SELECT ON shop.* TO 'hune_bad_role_nodef'@'%';
GRANT r_write TO 'hune_bad_role_nodef'@'%';
CREATE USER 'hune_bad_mysqldb'@'%' IDENTIFIED WITH caching_sha2_password BY '@BAD_PASSWORD@' REQUIRE SSL;
GRANT SELECT ON shop.* TO 'hune_bad_mysqldb'@'%';
-- The grant on shop lets the login with the database shop pass, so the check M1 finds the grant on mysql.
GRANT SELECT ON mysql.* TO 'hune_bad_mysqldb'@'%';
CREATE USER 'hune_bad_proxy'@'%' IDENTIFIED WITH caching_sha2_password BY '@BAD_PASSWORD@' REQUIRE SSL;
GRANT SELECT ON shop.* TO 'hune_bad_proxy'@'%';
GRANT PROXY ON 'hune_ro'@'%' TO 'hune_bad_proxy'@'%';
CREATE USER 'hune_bad_process'@'%' IDENTIFIED WITH caching_sha2_password BY '@BAD_PASSWORD@' REQUIRE SSL;
GRANT PROCESS ON *.* TO 'hune_bad_process'@'%';
GRANT SELECT ON shop.* TO 'hune_bad_process'@'%';
CREATE USER 'hune_bad_dynamic'@'%' IDENTIFIED WITH caching_sha2_password BY '@BAD_PASSWORD@' REQUIRE SSL;
GRANT SYSTEM_VARIABLES_ADMIN ON *.* TO 'hune_bad_dynamic'@'%';
GRANT SELECT ON shop.* TO 'hune_bad_dynamic'@'%';
CREATE USER 'hune_bad_tmp'@'%' IDENTIFIED WITH caching_sha2_password BY '@BAD_PASSWORD@' REQUIRE SSL;
GRANT SELECT, CREATE TEMPORARY TABLES ON shop.* TO 'hune_bad_tmp'@'%';
CREATE USER 'hune_bad_wild'@'%' IDENTIFIED WITH caching_sha2_password BY '@BAD_PASSWORD@' REQUIRE SSL;
GRANT SELECT ON shop.* TO 'hune_bad_wild'@'%';
-- In a grant on a database, `_` is a wildcard: `my_ql` matches `mysql` (M1 refuses it, 8e.13).
GRANT SELECT ON `my_ql`.* TO 'hune_bad_wild'@'%';

FLUSH PRIVILEGES;
