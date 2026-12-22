CREATE TABLE dictionary_source (
    source     TEXT    PRIMARY KEY NOT NULL,
    validator  TEXT,
    checked_at INTEGER NOT NULL
) STRICT;

CREATE TABLE dictionary_catalogue (
    source      TEXT    NOT NULL,
    key         TEXT    NOT NULL,
    from_lang   TEXT    NOT NULL,
    to_lang     TEXT    NOT NULL,
    name        TEXT,
    native_name TEXT,
    words       INTEGER NOT NULL,
    version     TEXT    NOT NULL,
    released    INTEGER,
    PRIMARY KEY (source, key)
) STRICT;

CREATE TABLE dictionary_installed (
    source       TEXT    NOT NULL,
    key          TEXT    NOT NULL,
    version      TEXT    NOT NULL,
    etymologies  INTEGER NOT NULL,
    installed_at INTEGER NOT NULL,
    PRIMARY KEY (source, key)
) STRICT;

INSERT INTO dictionary_installed (source, key, version, etymologies, installed_at)
SELECT 'reader-dict-monolingual',
       lang,
       date(installed_version, 'unixepoch'),
       0,
       installed_at
FROM reader_dict_monolingual_installed;

DROP TABLE reader_dict_monolingual_installed;
DROP TABLE reader_dict_monolingual_metadata;
