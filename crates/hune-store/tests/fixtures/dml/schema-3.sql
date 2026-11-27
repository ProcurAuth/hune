-- The DML of schema 3: the statements of the binary of schema 3 (P1 to P27, P30, P32 and the two helper
-- statements), frozen. A unit test of hune-store compares each entry with the constant of the binary.
-- Format: see schema-2.sql (the parameter and result types are those that the binary of schema 3 uses). A schema step of number 4 or more adds a new file of this kind.

-- @stmt P1
-- @result server_encoding:text
SHOW server_encoding

-- @stmt P2
-- @result #0:bool
SELECT to_regclass('public.hune_schema') IS NOT NULL

-- @stmt P32
-- @result #0:i32,#1:i32?
SELECT s.version, (to_jsonb(s) ->> 'min_reader')::integer FROM hune_schema s WHERE s.id

-- @stmt P22
-- @param text:f1
-- @param text:Folder one
-- @param time:now
INSERT INTO hune_folders (id, title, created_at, updated_at) VALUES ($1, $2, $3, $3)
  ON CONFLICT (id) DO NOTHING

-- @stmt P23
-- @param text:f1
-- @param text:Folder renamed
-- @param time:now
UPDATE hune_folders SET title = $2,
       updated_at = CASE WHEN title = $2 THEN updated_at ELSE $3 END WHERE id = $1

-- @stmt P14
-- @param text:f1
SELECT 1 FROM hune_folders WHERE id = $1 FOR SHARE

-- @stmt P12
SELECT pg_advisory_xact_lock(8532464671393841154)

-- @stmt P16
-- @param text:d1
-- @param text?:f1
-- @param i64:1
-- @param text:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef
-- @param i32:3
-- @param text:Title
-- @param text:{}
-- @param time:now
-- @param text:fixture
-- @set
-- @param text:d2
-- @param text?:NULL
-- @param i64:1
-- @param text:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef
-- @param i32:3
-- @param text:Title root
-- @param text:{}
-- @param time:now
-- @param text:fixture
INSERT INTO hune_dashboards (uid, folder_id, version, etag, format_version, title,
                              document, updated_at, updated_by)
  VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9) ON CONFLICT (uid) DO NOTHING

-- @stmt P15
-- @param text:d1
-- @param i64:1
-- @param text:save
-- @param text?:f1
-- @param text?:{}
-- @param text?:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef
-- @param time:now
-- @param text:fixture
-- @param text:message
-- @param text?:a0000000-0000-4000-8000-000000000001
-- @set
-- @param text:d2
-- @param i64:1
-- @param text:create
-- @param text?:NULL
-- @param text?:{}
-- @param text?:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef
-- @param time:now
-- @param text:fixture
-- @param text:message
-- @param text?:a0000000-0000-4000-8000-000000000002
-- @set
-- @param text:d2
-- @param i64:2
-- @param text:delete
-- @param text?:NULL
-- @param text?:NULL
-- @param text?:NULL
-- @param time:now
-- @param text:fixture
-- @param text:gone
-- @param text?:NULL
INSERT INTO hune_versions (uid, version, kind, folder_id, document, etag,
                            saved_at, saved_by, message, save_id)
  VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10::text::uuid)

-- @stmt P17
-- @param text:d1
-- @param text?:f1
-- @param i64:2
-- @param text:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef
-- @param i32:3
-- @param text:Title two
-- @param text:{}
-- @param time:now
-- @param text:fixture
-- @set
-- @param text:d2
-- @param text?:NULL
-- @param i64:2
-- @param text:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef
-- @param i32:3
-- @param text:Title root two
-- @param text:{}
-- @param time:now
-- @param text:fixture
UPDATE hune_dashboards SET folder_id = $2, version = $3, etag = $4, format_version = $5,
       title = $6, document = $7, updated_at = $8, updated_by = $9 WHERE uid = $1

-- @stmt P9
-- @result folder_id:text?,etag:text,document:text,updated_at:time,updated_by:text
-- @param text:d1
-- @set
-- @param text:d2
SELECT folder_id, version, etag, document, updated_at, updated_by
  FROM hune_dashboards WHERE uid = $1 FOR UPDATE

-- @stmt P4
-- @result id:text,title:text
SELECT id, title FROM hune_folders ORDER BY id COLLATE "C"

-- @stmt P5
-- @result uid:text,folder_id:text?,etag:text,document:text,updated_at:time,updated_by:text,h_version:i64?,h_etag:text?
SELECT d.uid, d.folder_id, d.version, d.etag, d.document, d.updated_at, d.updated_by,
       h.version AS h_version, h.etag AS h_etag
  FROM hune_dashboards d
  LEFT JOIN LATERAL (SELECT v.version, v.etag FROM hune_versions v
                      WHERE v.uid = d.uid ORDER BY v.version DESC LIMIT 1) h ON true
 ORDER BY d.uid COLLATE "C"

-- @stmt P6
-- @result uid:text,folder_id:text?,etag:text
SELECT uid, folder_id, etag FROM hune_dashboards ORDER BY uid COLLATE "C"

-- @stmt P7
-- @result uid:text,folder_id:text?,etag:text,document:text,updated_at:time,updated_by:text,h_version:i64?,h_etag:text?
-- @param texts:d1,d2
SELECT d.uid, d.folder_id, d.version, d.etag, d.document, d.updated_at, d.updated_by,
       h.version AS h_version, h.etag AS h_etag
  FROM hune_dashboards d
  LEFT JOIN LATERAL (SELECT v.version, v.etag FROM hune_versions v
                      WHERE v.uid = d.uid ORDER BY v.version DESC LIMIT 1) h ON true
 WHERE d.uid = ANY($1::text[]) ORDER BY d.uid COLLATE "C"

-- @stmt P8
-- @result uid:text,folder_id:text?,etag:text,document:text,updated_at:time,updated_by:text,h_version:i64?,h_etag:text?
-- @param text:d1
-- @set
-- @param text:d2
SELECT d.uid, d.folder_id, d.version, d.etag, d.document, d.updated_at, d.updated_by,
       h.version AS h_version, h.etag AS h_etag
  FROM hune_dashboards d
  LEFT JOIN LATERAL (SELECT v.version, v.etag FROM hune_versions v
                      WHERE v.uid = d.uid ORDER BY v.version DESC LIMIT 1) h ON true
 WHERE d.uid = $1

-- @stmt P10
-- @result version:i64,kind:text,folder_id:text?,etag:text?
-- @param text:d1
-- @param text:a0000000-0000-4000-8000-000000000001
-- @set
-- @param text:d2
-- @param text:a0000000-0000-4000-8000-000000000002
SELECT version, kind, folder_id, etag FROM hune_versions
 WHERE uid = $1 AND save_id = $2::text::uuid

-- @stmt P11
-- @result version:i64,etag:text?,folder_id:text?
-- @param text:d1
-- @set
-- @param text:d2
SELECT version, etag, folder_id FROM hune_versions
 WHERE uid = $1 ORDER BY version DESC LIMIT 1

-- @stmt P13
-- @result #0:i64,#1:i64
SELECT (SELECT count(*) FROM hune_dashboards), (SELECT count(*) FROM hune_folders)

-- @stmt P20
-- @result version:i64,kind:text,folder_id:text?,etag:text?,saved_at:time,saved_by:text,message:text,save_id:text?,octet_length:i32?
-- @param text:d1
-- @param i64:100
-- @param i64:10
-- @set
-- @param text:d2
-- @param i64:100
-- @param i64:10
SELECT version, kind, folder_id, etag, saved_at, saved_by, message, save_id::text,
       octet_length(document)
  FROM hune_versions WHERE uid = $1 AND version < $2 ORDER BY version DESC LIMIT $3

-- @stmt P21
-- @result kind:text,folder_id:text?,document:text?,etag:text?,saved_at:time,saved_by:text,message:text,save_id:text?
-- @param text:d1
-- @param i64:1
-- @set
-- @param text:d2
-- @param i64:2
SELECT kind, folder_id, document, etag, saved_at, saved_by, message, save_id::text
  FROM hune_versions WHERE uid = $1 AND version = $2

-- @stmt P25
-- @result uid:text
SELECT uid FROM (SELECT uid FROM hune_versions UNION SELECT uid FROM hune_dashboards) u
 ORDER BY uid COLLATE "C"

-- @stmt P26
-- @result version:i64,kind:text,folder_id:text?,document:text?,etag:text?,saved_at:time,saved_by:text,message:text,save_id:text?
-- @param text:d1
-- @set
-- @param text:d2
SELECT version, kind, folder_id, document, etag, saved_at, saved_by, message, save_id::text
  FROM hune_versions WHERE uid = $1 ORDER BY version

-- @stmt P27
-- @result #0:i64
SELECT (SELECT count(*) FROM hune_folders) + (SELECT count(*) FROM hune_dashboards)
     + (SELECT count(*) FROM hune_versions)

-- @stmt P_FOLDER_OF
-- @result folder_id:text?
-- @param text:d1
-- @set
-- @param text:d2
SELECT folder_id FROM hune_dashboards WHERE uid = $1

-- @stmt P_UID_KNOWN
-- @result #0:bool
-- @param text:d1
-- @set
-- @param text:d2
SELECT EXISTS (SELECT 1 FROM hune_dashboards WHERE uid = $1)
    OR EXISTS (SELECT 1 FROM hune_versions WHERE uid = $1)

-- @stmt P30
-- @result #0:bool,#1:bool
SELECT r.rolsuper,
       EXISTS (SELECT 1 FROM pg_tables t
                WHERE t.schemaname = 'public'
                  AND t.tablename IN ('hune_schema', 'hune_folders', 'hune_dashboards', 'hune_versions')
                  AND pg_has_role(current_user, t.tableowner, 'MEMBER'))
  FROM pg_roles r WHERE r.rolname = current_user

-- @stmt P19
-- @param text:d1
-- @param i64:1
-- @set
-- @param text:d2
-- @param i64:2
DELETE FROM hune_versions WHERE uid = $1 AND version <= $2

-- @stmt P18
-- @param text:d1
-- @set
-- @param text:d2
DELETE FROM hune_dashboards WHERE uid = $1

-- @stmt P24
-- @param text:f1
DELETE FROM hune_folders WHERE id = $1
