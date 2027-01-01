-- The price list of reader.dict, as last read from /api/v1/prices. Replaced as
-- a whole on every successful check, and kept when a check fails.
--
-- reader.dict sells by type, not by dictionary: every bilingual dictionary has
-- the same price, and so has every universal one. A row therefore belongs to a
-- type. A dictionary finds its price through its kind, which follows from its
-- key in dictionary_catalogue: `es-fr` is bilingual and costs the `single`
-- price, `all-fr` is universal and costs the `universal` price.
CREATE TABLE reader_dict_price (
    -- The type as reader.dict names it. `single` and `universal` are used;
    -- others, such as bundles, are stored and ignored.
    type     TEXT    PRIMARY KEY NOT NULL,
    -- Amount in the smallest unit of the currency: 499 is 4.99.
    cents    INTEGER NOT NULL,
    -- ISO 4217 code, such as EUR.
    currency TEXT    NOT NULL
) STRICT;
