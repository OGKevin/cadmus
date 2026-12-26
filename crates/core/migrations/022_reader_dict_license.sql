-- The reader.dict license of this e-reader: the token that proves what was
-- bought. There is one per origin, created by the first Purchase or Restore.
CREATE TABLE reader_dict_license (
    -- Base address of the server that issued the token. It keeps the license of
    -- a development server apart from the one of the real site.
    origin   TEXT    PRIMARY KEY NOT NULL,
    -- The license token, encrypted with the device key.
    token    BLOB    NOT NULL,
    -- 1 after reader.dict refused the token. The row stays, so that the
    -- Companion page can say so, until a Purchase or Restore brings a new token.
    rejected INTEGER NOT NULL DEFAULT 0
) STRICT;

-- The dictionaries of the license, as last reported by /api/v1/license.
-- A successful check replaces the unflagged items and keeps those that need
-- restoring until the answer reports them again.
CREATE TABLE reader_dict_license_item (
    -- The license the item belongs to.
    origin        TEXT NOT NULL REFERENCES reader_dict_license(origin) ON DELETE CASCADE,
    -- The dictionary as reader.dict names it: `es-fr`, `all-fr`, or `fr-fr` for
    -- a free one from a bundle. Not a foreign key to dictionary_catalogue: the
    -- catalogue is deleted and filled again on every check and can lose a
    -- dictionary that was bought, and `fr-fr` has the key `fr` there.
    dictionary    TEXT NOT NULL,
    -- `pending` until paid, `active`, `revoked` after a refund, or `unknown` for
    -- a status this version does not know.
    status        TEXT NOT NULL CHECK (status IN ('pending', 'active', 'revoked', 'unknown')),
    -- Order number of the Purchase, shown to the user.
    purchase      TEXT,
    -- 1 after reader.dict refused the license token. The dictionary may still
    -- be restorable, so the row stays until a license check reports the
    -- dictionary again or the user removes it.
    needs_restore INTEGER NOT NULL DEFAULT 0 CHECK (needs_restore IN (0, 1)),
    PRIMARY KEY (origin, dictionary)
) STRICT;

-- Purchases and Restores that wait for the user. A row is deleted when a
-- license check shows the result, or when the request can no longer succeed.
CREATE TABLE reader_dict_request (
    -- The license the request belongs to. A new license is saved together with
    -- its first request.
    origin     TEXT    NOT NULL REFERENCES reader_dict_license(origin) ON DELETE CASCADE,
    -- `purchase` or `restore`.
    kind       TEXT    NOT NULL CHECK (kind IN ('purchase', 'restore')),
    -- The dictionary being bought, as in reader_dict_license_item, and not a
    -- foreign key for the reason given there. Empty for a Restore, which allows
    -- one Restore at a time.
    dictionary TEXT    NOT NULL,
    -- The code to compare on the payment page, or to type for a Restore.
    code       TEXT    NOT NULL,
    -- Address of the payment page. NULL for a Restore.
    url        TEXT,
    -- Unix time in seconds when the code stops working. reader.dict does not
    -- send it, so Cadmus sets it to one hour after it asked for the code.
    deadline   INTEGER NOT NULL,
    PRIMARY KEY (origin, kind, dictionary),
    CHECK ((kind = 'restore') = (dictionary = '')),
    UNIQUE (origin, code)
) STRICT;
