#!/bin/sh
# Apply the fixture of the job `mysqlsource` in a disposable MySQL or MariaDB container, at its first start (16.9d).
#
# The script tests/ci/mysqlsource.sh mounts this file as /docker-entrypoint-initdb.d/10-hune-apply.sh and the
# folder of the fixture as /fixtures. The entrypoint of the official image runs the file one time, with the
# temporary server that listens on the socket only. The data of init-common.sql and the accounts of
# init-mysql.sql or init-mariadb.sql go to the client of the image. The files hold no password: this script
# replaces the names @RO_PASSWORD@, @BAD_PASSWORD@ and @PLUGIN_PASSWORD@ in the stream, and the stream never
# touches the disk.
#
# Environment (all mandatory): HUNE_MYS_PRODUCT (mysql or mariadb), HUNE_MYS_ADMIN_PASSWORD (the password of
# root), HUNE_MYS_RO_PASSWORD, HUNE_MYS_BAD_PASSWORD, HUNE_MYS_PLUGIN_PASSWORD.
# Environment (optional): HUNE_MYS_FIXTURE (default /fixtures).
# A password has letters and digits only (the script tests/ci/mysqlsource.sh makes hexadecimal passwords).
set -eu

: "${HUNE_MYS_PRODUCT:?HUNE_MYS_PRODUCT is not set}"
: "${HUNE_MYS_ADMIN_PASSWORD:?HUNE_MYS_ADMIN_PASSWORD is not set}"
: "${HUNE_MYS_RO_PASSWORD:?HUNE_MYS_RO_PASSWORD is not set}"
: "${HUNE_MYS_BAD_PASSWORD:?HUNE_MYS_BAD_PASSWORD is not set}"
: "${HUNE_MYS_PLUGIN_PASSWORD:?HUNE_MYS_PLUGIN_PASSWORD is not set}"
dir=${HUNE_MYS_FIXTURE:-/fixtures}

case $HUNE_MYS_PRODUCT in
mysql) client=mysql ;;
mariadb) client=mariadb ;;
*) echo "apply.sh: HUNE_MYS_PRODUCT is '$HUNE_MYS_PRODUCT' (use mysql or mariadb)" >&2; exit 1 ;;
esac
for pw in "$HUNE_MYS_RO_PASSWORD" "$HUNE_MYS_BAD_PASSWORD" "$HUNE_MYS_PLUGIN_PASSWORD"; do
    case $pw in
    '' | *[!A-Za-z0-9]*) echo "apply.sh: a password is empty or has a character that is not a letter or a digit" >&2; exit 1 ;;
    esac
done
for f in init-common.sql "init-$HUNE_MYS_PRODUCT.sql"; do
    [ -r "$dir/$f" ] || { echo "apply.sh: $dir/$f is not readable" >&2; exit 1; }
done

# The password of root goes to the client in the environment, not in the arguments. The client reads the
# socket of the temporary server.
export MYSQL_PWD=$HUNE_MYS_ADMIN_PASSWORD
if [ "$HUNE_MYS_PRODUCT" = mariadb ]; then
    # The first INSTALL of auth_mysql_sha2 finds no RSA key file and closes the connection, but the plugin stays
    # installed and works with TLS. The script tests the state of the plugin, not the result of the statement.
    "$client" --user=root -e "INSTALL SONAME 'auth_mysql_sha2'" >/dev/null 2>&1 || true
    state=$("$client" --user=root -N -B -e "SELECT PLUGIN_STATUS FROM information_schema.PLUGINS WHERE PLUGIN_NAME = 'caching_sha2_password'")
    [ "$state" = ACTIVE ] || { echo "apply.sh: the plugin caching_sha2_password is '$state', not ACTIVE" >&2; exit 1; }
fi
{
    cat "$dir/init-common.sql"
    sed -e "s/@RO_PASSWORD@/$HUNE_MYS_RO_PASSWORD/g" \
        -e "s/@BAD_PASSWORD@/$HUNE_MYS_BAD_PASSWORD/g" \
        -e "s/@PLUGIN_PASSWORD@/$HUNE_MYS_PLUGIN_PASSWORD/g" "$dir/init-$HUNE_MYS_PRODUCT.sql"
} | "$client" --user=root --default-character-set=utf8mb4 --binary-mode --comments
