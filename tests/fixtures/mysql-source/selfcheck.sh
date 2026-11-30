#!/bin/sh
# Self check of the fixture of the job `mysqlsource` (16.9d): do the data and the accounts of the fixture
# have the shape that the cases expect? It does not need the source code of Hune.
#
# Use: selfcheck.sh CONTAINER
# The container runs one server that apply.sh prepared. The script uses `docker exec` and the command line
# client of the image, so it sends nothing outside the container. It connects as root through the socket, and as
# each account through TCP with TLS and the name `localhost` (the name of the certificate).
# Environment (mandatory): HUNE_MYS_PRODUCT (mysql or mariadb), HUNE_MYS_ADMIN_PASSWORD, HUNE_MYS_RO_PASSWORD,
#   HUNE_MYS_BAD_PASSWORD, HUNE_MYS_PLUGIN_PASSWORD. Environment (optional): DOCKER (default docker).
# Output: one line "ok" or "FAIL" for each check, and the line "info" for a value that the script only reports.
#   The last line is a summary. Exit code: 0 when all checks pass, 1 else.
#
# The checks:
#   FX01 to FX07  the product, TLS, the data, the types, the definer function and the view that calls it.
#   MY15          the account alone (8e.14): each statement of the list fails with its error number.
#   FX20 to FX39  the plugin, the grant line and the login of each account.
set -eu

CONTAINER=${1:?use: selfcheck.sh CONTAINER}
DOCKER=${DOCKER:-docker}
PRODUCT=${HUNE_MYS_PRODUCT:?HUNE_MYS_PRODUCT is not set}
: "${HUNE_MYS_ADMIN_PASSWORD:?}" "${HUNE_MYS_RO_PASSWORD:?}" "${HUNE_MYS_BAD_PASSWORD:?}" "${HUNE_MYS_PLUGIN_PASSWORD:?}"

case $PRODUCT in
mysql)
    CLIENT=mysql
    TLS="--ssl-mode=VERIFY_IDENTITY --ssl-ca=/certs/ca.pem"
    NOTLS="--ssl-mode=DISABLED"
    ;;
mariadb)
    CLIENT=mariadb
    TLS="--ssl --ssl-ca=/certs/ca.pem --ssl-verify-server-cert"
    NOTLS="--skip-ssl"
    ;;
*)
    echo "selfcheck.sh: HUNE_MYS_PRODUCT is '$PRODUCT' (use mysql or mariadb)" >&2
    exit 1
    ;;
esac

failed=0
checked=0

# admin : run the SQL on the standard input as root through the socket. Print the rows with no header, and the
# errors. The function always returns 0: the callers compare the text.
admin() {
    MYSQL_PWD=$HUNE_MYS_ADMIN_PASSWORD "$DOCKER" exec -i -e MYSQL_PWD "$CONTAINER" \
        "$CLIENT" --user=root --default-character-set=utf8mb4 --batch --skip-column-names --binary-mode 2>&1 || true
}

# as USER PASSWORD [OPTION...] : run the SQL on the standard input as the account, through TCP. The options
# are the TLS options of the product, or the options that the caller gives. The function always returns 0.
as() {
    as_user=$1
    as_pw=$2
    shift 2
    if [ "$#" -eq 0 ]; then
        # shellcheck disable=SC2086
        set -- $TLS
    fi
    MYSQL_PWD=$as_pw "$DOCKER" exec -i -e MYSQL_PWD "$CONTAINER" \
        "$CLIENT" --user="$as_user" --host=localhost --protocol=tcp "$@" \
        --default-character-set=utf8mb4 --batch --skip-column-names --binary-mode 2>&1 || true
}

# check NAME EXPECTED ACTUAL : compare two texts.
check() {
    checked=$((checked + 1))
    if [ "$2" = "$3" ]; then
        echo "ok      $1"
    else
        echo "FAIL    $1: expected '$2', got '$3'"
        failed=$((failed + 1))
    fi
}

# errno TEXT : the number of the first line "ERROR <number> (...)" of the text, or "none".
errno() {
    n=$(printf '%s\n' "$1" | sed -n 's/^ERROR \([0-9][0-9]*\).*/\1/p' | head -n 1)
    printf '%s\n' "${n:-none}"
}

# ---- FX01: the product ----
version=$(printf 'SELECT @@version;\n' | admin)
case $version in *MariaDB*) got=mariadb ;; *) got=mysql ;; esac
check "FX01 product $PRODUCT ($version)" "$PRODUCT" "$got"

# ---- FX02: TLS with the test CA and the name localhost ----
cipher=$(printf "SHOW SESSION STATUS LIKE 'Ssl_cipher';\n" | as hune_ro "$HUNE_MYS_RO_PASSWORD" | cut -f 2)
case $cipher in '' | ERROR*) got="no tls: $cipher" ;; *) got=tls ;; esac
check "FX02 hune_ro logs in with TLS, the CA and the name localhost" tls "$got"

# ---- FX03: the data ----
check "FX03a shop.orders has 10,000 rows with the ids 1 to 10000" "10000	1	10000" \
    "$(printf 'SELECT COUNT(*), MIN(id), MAX(id) FROM shop.orders;\n' | as hune_ro "$HUNE_MYS_RO_PASSWORD")"
check "FX03b shop.node_load has 6,483 rows (7.63)" "6483" \
    "$(printf 'SELECT COUNT(*) FROM shop.node_load;\n' | as hune_ro "$HUNE_MYS_RO_PASSWORD")"
check "FX03c shop.types has 5 rows and shop.types_refused has 2 rows" "5	2" \
    "$(printf 'SELECT (SELECT COUNT(*) FROM shop.types), (SELECT COUNT(*) FROM shop.types_refused);\n' | as hune_ro "$HUNE_MYS_RO_PASSWORD")"
check "FX03d the table shop.audit is empty" "0" \
    "$(printf 'SELECT COUNT(*) FROM shop.audit;\n' | admin)"
check "FX03e the database other holds one row that hune_ro cannot read" "1" \
    "$(printf 'SELECT COUNT(*) FROM other.t;\n' | admin)"

# ---- FX04: the types of 7.67 ----
columns=$(printf "SELECT GROUP_CONCAT(DATA_TYPE ORDER BY ORDINAL_POSITION SEPARATOR ',') FROM information_schema.COLUMNS WHERE TABLE_SCHEMA = 'shop' AND TABLE_NAME = 'types';\n" | admin)
# MariaDB reports its JSON column as longtext, MySQL as json.
case $PRODUCT in mariadb) json_type=longtext ;; *) json_type=json ;; esac
expected="int,tinyint,tinyint,smallint,smallint,mediumint,mediumint,int,int,bigint,bigint,tinyint,year,float,double,decimal,bit,bit,bit,bit,date,datetime,datetime,timestamp,time,char,varchar,tinytext,text,mediumtext,longtext,enum,set,$json_type"
check "FX04a the column types of shop.types" "$expected" "$columns"
check "FX04b the maximum values (row 2)" "18446744073709551615	99999999999999999999999999999.999999999	2155	838:59:59.000	9999-12-31 23:59:59.999" \
    "$(printf 'SELECT c_bigint_u, c_decimal, c_year, c_time, c_datetime FROM shop.types WHERE id = 2;\n' | as hune_ro "$HUNE_MYS_RO_PASSWORD")"
check "FX04c the zero dates (row 4)" "0000-00-00	2026-00-15 00:00:00.000000	0000-00-00 00:00:00" \
    "$(printf 'SELECT c_date, c_datetime6, c_timestamp FROM shop.types WHERE id = 4;\n' | as hune_ro "$HUNE_MYS_RO_PASSWORD")"
check "FX04d the NULL row (row 5) holds 33 NULL values" "33" \
    "$(printf 'SELECT * FROM shop.types WHERE id = 5;\n' | as hune_ro "$HUNE_MYS_RO_PASSWORD" | tr '\t' '\n' | grep -c '^NULL$' || true)"
check "FX04e the text with Unicode characters (row 3)" "héllo wörld ✓ 日本語" \
    "$(printf 'SELECT c_varchar FROM shop.types WHERE id = 3;\n' | as hune_ro "$HUNE_MYS_RO_PASSWORD")"
check "FX04f the refused types are in shop.types_refused" "binary,varbinary,blob,geometry,point" \
    "$(printf "SELECT GROUP_CONCAT(DATA_TYPE ORDER BY ORDINAL_POSITION SEPARATOR ',') FROM information_schema.COLUMNS WHERE TABLE_SCHEMA = 'shop' AND TABLE_NAME = 'types_refused' AND COLUMN_NAME <> 'id';\n" | admin)"

# ---- FX05: the definer function and the view that calls it ----
check "FX05a shop.f is a function with SQL SECURITY DEFINER that modifies data" "DEFINER	MODIFIES SQL DATA" \
    "$(printf "SELECT SECURITY_TYPE, SQL_DATA_ACCESS FROM information_schema.ROUTINES WHERE ROUTINE_SCHEMA = 'shop' AND ROUTINE_NAME = 'f';\n" | admin)"
# The read of the view in a transaction that is not read only would write a row of shop.audit. This check
# opens a read-only transaction, so the server refuses the write (error 1792), and the table stays empty.
out=$(printf 'START TRANSACTION READ ONLY;\nSELECT * FROM shop.v;\nROLLBACK;\n' | as hune_ro "$HUNE_MYS_RO_PASSWORD")
check "FX05b the view shop.v in a read-only transaction fails with 1792" 1792 "$(errno "$out")"
check "FX05c the table shop.audit is still empty" "0" "$(printf 'SELECT COUNT(*) FROM shop.audit;\n' | admin)"

# ---- FX06: the account hune_ro ----
check "FX06a hune_ro has the plugin of its product, REQUIRE SSL and MAX_USER_CONNECTIONS 18" \
    "$([ "$PRODUCT" = mysql ] && echo caching_sha2_password || echo mysql_native_password)	18	ANY" \
    "$(printf "SELECT plugin, max_user_connections, ssl_type FROM mysql.user WHERE user = 'hune_ro';\n" | admin)"
check "FX06b hune_ro has no role and no applicable role" "0	$([ "$PRODUCT" = mysql ] && echo NONE || echo NULL)" \
    "$(printf 'SELECT (SELECT COUNT(*) FROM information_schema.APPLICABLE_ROLES), CURRENT_ROLE();\n' | as hune_ro "$HUNE_MYS_RO_PASSWORD")"
out=$(printf 'SELECT 1;\n' | as hune_ro "$HUNE_MYS_RO_PASSWORD" $NOTLS)
check "FX06c hune_ro cannot log in without TLS (REQUIRE SSL)" 1045 "$(errno "$out")"
grants=$(printf 'SHOW GRANTS FOR CURRENT_USER();\n' | as hune_ro "$HUNE_MYS_RO_PASSWORD")
check "FX06d hune_ro has two grant lines: USAGE and SELECT on shop.*" "2" "$(printf '%s\n' "$grants" | wc -l | tr -d ' ')"
info_grants=$(printf '%s\n' "$grants" | sed "s/PASSWORD '[^']*'/PASSWORD '<hash>'/")
echo "info    FX06 SHOW GRANTS of hune_ro: $(printf '%s' "$info_grants" | tr '\n' '|')"

# ---- MY15: the account alone ----
# stmt NAME EXPECTED SQL : run one statement as hune_ro and compare the error number.
stmt() {
    out=$(printf '%s;\n' "$3" | as hune_ro "$HUNE_MYS_RO_PASSWORD")
    check "MY15 $1" "$2" "$(errno "$out")"
}
stmt "INSERT fails with 1142" 1142 "INSERT INTO shop.orders (id) VALUES (1)"
stmt "UPDATE fails with 1142" 1142 "UPDATE shop.orders SET id = 2"
stmt "DELETE fails with 1142" 1142 "DELETE FROM shop.orders"
stmt "CREATE TABLE fails with 1142" 1142 "CREATE TABLE shop.x (a INT)"
stmt "DROP TABLE fails with 1142" 1142 "DROP TABLE shop.orders"
# Measured on MySQL 8.4, 26.10 and MariaDB 11.4, 12.3: an account with no FILE gets 1227 for INTO OUTFILE.
stmt "SELECT INTO OUTFILE fails with 1227 (account with no FILE)" 1227 "SELECT * FROM shop.orders INTO OUTFILE '/tmp/x'"
stmt "SELECT INTO DUMPFILE fails with 1227 (account with no FILE)" 1227 "SELECT 1 INTO DUMPFILE '/tmp/y'"
stmt "SELECT from mysql.user fails with 1142" 1142 "SELECT authentication_string FROM mysql.user"
stmt "CREATE TEMPORARY TABLE fails with 1044" 1044 "CREATE TEMPORARY TABLE shop.t (a INT)"
stmt "CALL fails with 1370" 1370 "CALL shop.p()"
stmt "a call of the function fails with 1370" 1370 "SELECT shop.f()"
stmt "SELECT from the database other fails with 1142" 1142 "SELECT * FROM other.t"
stmt "SET GLOBAL fails with 1227" 1227 "SET GLOBAL sql_mode = ''"
stmt "LOAD DATA INFILE fails with 1045" 1045 "LOAD DATA INFILE '/etc/hostname' INTO TABLE shop.audit"
stmt "LOCK TABLES fails with 1044" 1044 "LOCK TABLES shop.orders READ"
stmt "GRANT fails with 1044" 1044 "GRANT SELECT ON shop.* TO hune_ro@'%'"
out=$(printf 'SELECT LOAD_FILE("/etc/hostname") IS NULL;\n' | as hune_ro "$HUNE_MYS_RO_PASSWORD")
check "MY15 LOAD_FILE gives NULL with no error (the account has no FILE)" 1 "$out"

# KILL of a connection of another account. The root connection runs SLEEP in the background.
MYSQL_PWD=$HUNE_MYS_ADMIN_PASSWORD "$DOCKER" exec -d -e MYSQL_PWD "$CONTAINER" \
    "$CLIENT" --user=root -e 'SELECT SLEEP(30)' >/dev/null 2>&1 || true
victim=""
tries=0
while [ -z "$victim" ] && [ "$tries" -lt 20 ]; do
    victim=$(printf "SELECT ID FROM information_schema.PROCESSLIST WHERE COMMAND = 'Query' AND INFO LIKE 'SELECT SLEEP(30)%%' AND INFO NOT LIKE '%%PROCESSLIST%%' LIMIT 1;\n" | admin | head -n 1)
    case $victim in '' | *[!0-9]*) victim=""; sleep 1 ;; esac
    tries=$((tries + 1))
done
if [ -n "$victim" ]; then
    out=$(printf 'KILL %s;\n' "$victim" | as hune_ro "$HUNE_MYS_RO_PASSWORD")
    check "MY15 KILL of a connection of another account fails with 1095" 1095 "$(errno "$out")"
    printf 'KILL %s;\n' "$victim" | admin >/dev/null
else
    check "MY15 KILL: the connection of root that sleeps was found" found "not found"
fi

# ---- The accounts ----
# user_check USER PLUGIN GRANT_PATTERN : the plugin, one grant line that matches the pattern, and a login with TLS.
user_check() {
    uc_user=$1
    uc_plugin=$2
    uc_pattern=$3
    uc_pw=$4
    check "FX20 $uc_user has the plugin $uc_plugin" "$uc_plugin" \
        "$(printf "SELECT plugin FROM mysql.user WHERE user = '%s';\n" "$uc_user" | admin)"
    uc_lines=$(printf "SHOW GRANTS FOR '%s'@'%%';\n" "$uc_user" | admin)
    if printf '%s\n' "$uc_lines" | grep -Eq "$uc_pattern"; then
        check "FX21 $uc_user has the grant line $uc_pattern" yes yes
    else
        check "FX21 $uc_user has the grant line $uc_pattern" yes "no ($(printf '%s' "$uc_lines" | sed "s/PASSWORD '[^']*'/PASSWORD '<hash>'/" | tr '\n' '|'))"
    fi
    uc_out=$(printf 'SELECT 1;\n' | as "$uc_user" "$uc_pw")
    check "FX22 $uc_user logs in with TLS" 1 "$uc_out"
}

case $PRODUCT in
mysql)
    ro_plugin=caching_sha2_password
    dyn_pattern='^GRANT SYSTEM_VARIABLES_ADMIN ON \*\.\* TO '
    ;;
mariadb)
    ro_plugin=mysql_native_password
    dyn_pattern='^GRANT CONNECTION ADMIN ON \*\.\* TO '
    ;;
esac
shop='`shop`\.\*'
user_check hune_ro "$ro_plugin" "^GRANT SELECT ON $shop TO " "$HUNE_MYS_RO_PASSWORD"
user_check hune_tbl "$ro_plugin" '^GRANT SELECT ON `shop`\.`orders` TO ' "$HUNE_MYS_RO_PASSWORD"
user_check hune_col "$ro_plugin" '^GRANT SELECT \(`(id`, `customer|customer`, `id)`\) ON `shop`\.`orders` TO ' "$HUNE_MYS_RO_PASSWORD"
case $PRODUCT in
mysql)
    user_check hune_sha256 sha256_password "^GRANT SELECT ON $shop TO " "$HUNE_MYS_PLUGIN_PASSWORD"
    ;;
mariadb)
    user_check hune_sha2 caching_sha2_password "^GRANT SELECT ON $shop TO " "$HUNE_MYS_PLUGIN_PASSWORD"
    user_check hune_ed ed25519 "^GRANT SELECT ON $shop TO " "$HUNE_MYS_PLUGIN_PASSWORD"
    # shellcheck disable=SC2086
    check "FX23 hune_nossl logs in with no TLS" 1 \
        "$(printf 'SELECT 1;\n' | as hune_nossl "$HUNE_MYS_PLUGIN_PASSWORD" $NOTLS)"
    check "FX24 hune_nossl has the plugin mysql_native_password and no REQUIRE SSL" "mysql_native_password	" \
        "$(printf "SELECT plugin, ssl_type FROM mysql.user WHERE user = 'hune_nossl';\n" | admin)"
    ;;
esac
user_check hune_bad_selectall "$ro_plugin" '^GRANT SELECT ON \*\.\* TO ' "$HUNE_MYS_BAD_PASSWORD"
user_check hune_bad_insert "$ro_plugin" "^GRANT SELECT, INSERT ON $shop TO " "$HUNE_MYS_BAD_PASSWORD"
user_check hune_bad_exec "$ro_plugin" "^GRANT SELECT, EXECUTE ON $shop TO " "$HUNE_MYS_BAD_PASSWORD"
user_check hune_bad_file "$ro_plugin" '^GRANT FILE ON \*\.\* TO ' "$HUNE_MYS_BAD_PASSWORD"
user_check hune_bad_grantopt "$ro_plugin" "^GRANT SELECT ON $shop TO .* WITH GRANT OPTION" "$HUNE_MYS_BAD_PASSWORD"
user_check hune_bad_role "$ro_plugin" '^GRANT `r_write`(@`%`)? TO `hune_bad_role`@' "$HUNE_MYS_BAD_PASSWORD"
user_check hune_bad_role_nodef "$ro_plugin" '^GRANT `r_write`(@`%`)? TO `hune_bad_role_nodef`@' "$HUNE_MYS_BAD_PASSWORD"
user_check hune_bad_mysqldb "$ro_plugin" '^GRANT SELECT ON `mysql`\.\* TO ' "$HUNE_MYS_BAD_PASSWORD"
user_check hune_bad_proxy "$ro_plugin" '^GRANT PROXY ON `hune_ro`@`%` TO ' "$HUNE_MYS_BAD_PASSWORD"
user_check hune_bad_process "$ro_plugin" '^GRANT PROCESS ON \*\.\* TO ' "$HUNE_MYS_BAD_PASSWORD"
user_check hune_bad_dynamic "$ro_plugin" "$dyn_pattern" "$HUNE_MYS_BAD_PASSWORD"
user_check hune_bad_tmp "$ro_plugin" "^GRANT SELECT, CREATE TEMPORARY TABLES ON $shop TO " "$HUNE_MYS_BAD_PASSWORD"
user_check hune_bad_wild "$ro_plugin" '^GRANT SELECT ON `my_ql`\.\* TO ' "$HUNE_MYS_BAD_PASSWORD"
# The role of hune_bad_role is active at login, and the role of hune_bad_role_nodef is not.
check "FX25 hune_bad_role has the active role r_write" "r_write" \
    "$(printf 'SELECT REPLACE(REPLACE(CURRENT_ROLE(), "`", ""), "@%%", "");\n' | as hune_bad_role "$HUNE_MYS_BAD_PASSWORD")"
check "FX26 hune_bad_role_nodef has no active role" "$([ "$PRODUCT" = mysql ] && echo NONE || echo NULL)" \
    "$(printf 'SELECT CURRENT_ROLE();\n' | as hune_bad_role_nodef "$HUNE_MYS_BAD_PASSWORD")"

# ---- Values that the cases read, for information ----
case $PRODUCT in mysql) limit_var=max_execution_time ;; *) limit_var=max_statement_time ;; esac
echo "info    A1 global $limit_var = $(printf 'SELECT @@global.%s;\n' "$limit_var" | admin), A2 global local_infile = $(printf 'SELECT @@global.local_infile;\n' | admin)"

if [ "$failed" -eq 0 ]; then
    echo "summary: $checked checks, all ok"
    exit 0
fi
echo "summary: $checked checks, $failed FAIL"
exit 1
