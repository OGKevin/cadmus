-- Every .index file found on disk. Several files can share one index, because
-- the words are stored once per content. dict_id is NULL while the file waits
-- for indexing.
CREATE TABLE dictionary_index_file (
    index_path TEXT    PRIMARY KEY NOT NULL,
    dict_id    INTEGER REFERENCES dictionary_index_meta(dict_id) ON DELETE SET NULL,
    mtime      INTEGER,
    size       INTEGER
);

INSERT OR IGNORE INTO dictionary_index_file (index_path, dict_id, mtime, size)
SELECT dict_path, dict_id, index_mtime, index_size
FROM dictionary_index_meta;

ALTER TABLE dictionary_index_meta DROP COLUMN dict_path;
ALTER TABLE dictionary_index_meta DROP COLUMN index_mtime;
ALTER TABLE dictionary_index_meta DROP COLUMN index_size;
