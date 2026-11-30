-- Data of the fixture of the job `mysqlsource` (16.9d). The same file runs on MySQL and on MariaDB.
-- It holds no password and no account: init-mysql.sql and init-mariadb.sql make the accounts.
-- The session has no strict mode, so the zero dates of the table `types` are legal.
SET SESSION sql_mode = '';
SET SESSION time_zone = '+00:00';

DROP DATABASE IF EXISTS shop;
DROP DATABASE IF EXISTS other;
CREATE DATABASE shop DEFAULT CHARACTER SET utf8mb4;
CREATE DATABASE other DEFAULT CHARACTER SET utf8mb4;

-- One column for each type of 7.67. The row 1 holds the minimum values, the row 2 the maximum values,
-- the row 3 usual values, the row 4 the dates that are not real dates, and the row 5 holds NULL.
CREATE TABLE shop.types (
    id           INT NOT NULL PRIMARY KEY,
    c_tinyint    TINYINT,
    c_tinyint_u  TINYINT UNSIGNED,
    c_smallint   SMALLINT,
    c_smallint_u SMALLINT UNSIGNED,
    c_mediumint  MEDIUMINT,
    c_mediumint_u MEDIUMINT UNSIGNED,
    c_int        INT,
    c_int_u      INT UNSIGNED,
    c_bigint     BIGINT,
    c_bigint_u   BIGINT UNSIGNED,
    c_bool       BOOLEAN,
    c_year       YEAR,
    c_float      FLOAT,
    c_double     DOUBLE,
    c_decimal    DECIMAL(38, 9),
    c_bit1       BIT(1),
    c_bit53      BIT(53),
    c_bit54      BIT(54),
    c_bit64      BIT(64),
    c_date       DATE,
    c_datetime   DATETIME(3),
    c_datetime6  DATETIME(6),
    c_timestamp  TIMESTAMP NULL,
    c_time       TIME(3),
    c_char       CHAR(8),
    c_varchar    VARCHAR(100),
    c_tinytext   TINYTEXT,
    c_text       TEXT,
    c_mediumtext MEDIUMTEXT,
    c_longtext   LONGTEXT,
    c_enum       ENUM('a', 'b', 'c'),
    c_set        SET('x', 'y', 'z'),
    c_json       JSON
) DEFAULT CHARACTER SET utf8mb4;

INSERT INTO shop.types VALUES
(1, -128, 0, -32768, 0, -8388608, 0, -2147483648, 0, -9223372036854775808, 0, 0, 1901,
 -3.402823466E+38, -1.7976931348623157E+308, -99999999999999999999999999999.999999999,
 b'0', 0, 0, 0,
 '1000-01-01', '1000-01-01 00:00:00.000', '1000-01-01 00:00:00.000000', '1970-01-01 00:00:01', '-838:59:59.000',
 '', '', '', '', '', '', 'a', '', '{}'),
(2, 127, 255, 32767, 65535, 8388607, 16777215, 2147483647, 4294967295, 9223372036854775807, 18446744073709551615, 1, 2155,
 3.402823466E+38, 1.7976931348623157E+308, 99999999999999999999999999999.999999999,
 b'1', 9007199254740991, 18014398509481983, 18446744073709551615,
 '9999-12-31', '9999-12-31 23:59:59.999', '9999-12-31 23:59:59.999999', '2038-01-19 03:14:07', '838:59:59.000',
 'abcdefgh', 'a varchar of the row 2', 'tiny', 'text', 'medium', 'long', 'c', 'x,y,z', '[1, 2, 3]'),
(3, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 1, 2026,
 0.1, 0.1, 12.5,
 b'1', 5, 6, 7,
 '2026-11-09', '2026-11-09 08:00:00.125', '2026-11-09 08:00:00.123456', '2026-11-09 08:00:00', '08:00:00.5',
 'ab', 'héllo wörld ✓ 日本語', 'a', 'a quote '' and a backslash \\', 'm', 'l', 'b', 'x,z', '{"a": [1, 2, {"b": null}], "s": "x"}'),
(4, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
 0, 0, 0,
 b'0', 0, 0, 0,
 '0000-00-00', '0000-00-00 00:00:00.000', '2026-00-15 00:00:00.000000', '0000-00-00 00:00:00', '00:00:00.000',
 '', '', '', '', '', '', 'a', '', 'null'),
(5, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL,
 NULL, NULL, NULL,
 NULL, NULL, NULL, NULL,
 NULL, NULL, NULL, NULL, NULL,
 NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL);

-- Types that 7.67 refuses. They are in a second table, so `SELECT * FROM shop.types` runs.
CREATE TABLE shop.types_refused (
    id            INT NOT NULL PRIMARY KEY,
    c_binary      BINARY(4),
    c_varbinary   VARBINARY(8),
    c_blob        BLOB,
    c_geometry    GEOMETRY,
    c_point       POINT
) DEFAULT CHARACTER SET utf8mb4;
INSERT INTO shop.types_refused VALUES
(1, 'abcd', 'abc', 'a blob', ST_GeomFromText('POINT(1 2)'), ST_GeomFromText('POINT(3 4)')),
(2, NULL, NULL, NULL, NULL, NULL);

-- 10,000 rows, made by SQL: n is the number of a row, from 1 to 10,000.
CREATE TABLE shop.orders (
    id       INT NOT NULL PRIMARY KEY,
    customer VARCHAR(50) NOT NULL,
    region   VARCHAR(8) NOT NULL,
    amount   DECIMAL(10, 2) NOT NULL,
    created  DATETIME NOT NULL,
    KEY orders_created (created)
) DEFAULT CHARACTER SET utf8mb4;
INSERT INTO shop.orders (id, customer, region, amount, created)
SELECT n,
       CONCAT('customer-', n MOD 100),
       ELT(n MOD 4 + 1, 'north', 'south', 'east', 'west'),
       ROUND(1 + (n MOD 997) * 1.01, 2),
       TIMESTAMP('2026-01-01 00:00:00') + INTERVAL n MINUTE
FROM (
    SELECT a.d + 10 * b.d + 100 * c.d + 1000 * e.d + 1 AS n
    FROM (SELECT 0 AS d UNION ALL SELECT 1 UNION ALL SELECT 2 UNION ALL SELECT 3 UNION ALL SELECT 4
          UNION ALL SELECT 5 UNION ALL SELECT 6 UNION ALL SELECT 7 UNION ALL SELECT 8 UNION ALL SELECT 9) a
    CROSS JOIN (SELECT 0 AS d UNION ALL SELECT 1 UNION ALL SELECT 2 UNION ALL SELECT 3 UNION ALL SELECT 4
          UNION ALL SELECT 5 UNION ALL SELECT 6 UNION ALL SELECT 7 UNION ALL SELECT 8 UNION ALL SELECT 9) b
    CROSS JOIN (SELECT 0 AS d UNION ALL SELECT 1 UNION ALL SELECT 2 UNION ALL SELECT 3 UNION ALL SELECT 4
          UNION ALL SELECT 5 UNION ALL SELECT 6 UNION ALL SELECT 7 UNION ALL SELECT 8 UNION ALL SELECT 9) c
    CROSS JOIN (SELECT 0 AS d UNION ALL SELECT 1 UNION ALL SELECT 2 UNION ALL SELECT 3 UNION ALL SELECT 4
          UNION ALL SELECT 5 UNION ALL SELECT 6 UNION ALL SELECT 7 UNION ALL SELECT 8 UNION ALL SELECT 9) e
) numbers;

-- The data of the worked example of 7.63: one sample each 10 s from 2026-11-09 08:00:00 to 14:00:00 UTC
-- (1794211200 to 1794232800) for three hosts. The column `load` needs backticks: LOAD is a reserved word.
CREATE TABLE shop.node_load (
    created_at DATETIME NOT NULL,
    host       VARCHAR(16) NOT NULL,
    env        VARCHAR(8) NOT NULL,
    `load`     DOUBLE NOT NULL,
    KEY node_load_time (created_at, host)
) DEFAULT CHARACTER SET utf8mb4;
INSERT INTO shop.node_load (created_at, host, env, `load`)
SELECT TIMESTAMP('2026-11-09 08:00:00') + INTERVAL (s.n * 10) SECOND,
       h.host,
       h.env,
       ROUND(1 + (s.n MOD 50) / 10, 1)
FROM (
    SELECT a.d + 10 * b.d + 100 * c.d + 1000 * e.d AS n
    FROM (SELECT 0 AS d UNION ALL SELECT 1 UNION ALL SELECT 2 UNION ALL SELECT 3 UNION ALL SELECT 4
          UNION ALL SELECT 5 UNION ALL SELECT 6 UNION ALL SELECT 7 UNION ALL SELECT 8 UNION ALL SELECT 9) a
    CROSS JOIN (SELECT 0 AS d UNION ALL SELECT 1 UNION ALL SELECT 2 UNION ALL SELECT 3 UNION ALL SELECT 4
          UNION ALL SELECT 5 UNION ALL SELECT 6 UNION ALL SELECT 7 UNION ALL SELECT 8 UNION ALL SELECT 9) b
    CROSS JOIN (SELECT 0 AS d UNION ALL SELECT 1 UNION ALL SELECT 2 UNION ALL SELECT 3 UNION ALL SELECT 4
          UNION ALL SELECT 5 UNION ALL SELECT 6 UNION ALL SELECT 7 UNION ALL SELECT 8 UNION ALL SELECT 9) c
    CROSS JOIN (SELECT 0 AS d UNION ALL SELECT 1 UNION ALL SELECT 2) e
) s
CROSS JOIN (SELECT 'a1' AS host, 'prod' AS env UNION ALL SELECT 'b''2', 'prod' UNION ALL SELECT 'c3', 'dev') h
WHERE s.n <= 2160;

-- The table that the definer function writes. It stays empty: no account of the tests can write it.
CREATE TABLE shop.audit (a INT);

-- A definer function that writes, a view that calls it (8e.14, MY08), and a procedure for the statement CALL.
-- MySQL has the binary log on, and it refuses a function that writes unless this variable is 1.
SET GLOBAL log_bin_trust_function_creators = 1;
DELIMITER //
CREATE DEFINER = CURRENT_USER FUNCTION shop.f() RETURNS INT SQL SECURITY DEFINER MODIFIES SQL DATA
BEGIN
    INSERT INTO shop.audit (a) VALUES (1);
    RETURN 1;
END//
CREATE DEFINER = CURRENT_USER PROCEDURE shop.p() SQL SECURITY DEFINER
BEGIN
    SELECT 1;
END//
DELIMITER ;
SET GLOBAL log_bin_trust_function_creators = 0;
CREATE DEFINER = CURRENT_USER SQL SECURITY DEFINER VIEW shop.v AS SELECT shop.f() AS n;

-- A table in a database that the accounts of the tests cannot read (MY18).
CREATE TABLE other.t (id INT NOT NULL PRIMARY KEY, secret VARCHAR(20));
INSERT INTO other.t VALUES (1, 'not for hune_ro');
