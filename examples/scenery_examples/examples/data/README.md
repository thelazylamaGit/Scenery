# NVDA historical observations

`nvda.csv` is the supplied 1,441-row weekly NVDA CSV, copied unchanged from
`nvidia-stock/src/data/NVDA Historical Data.csv` in the Canvas Commons project.
`nvda.rs` reads its Date and Price columns into chronological chart points
(Unix milliseconds, USD). Examples can share this asset module without
repeating the source-specific date and number parsing. It is a reader for this
bundled file, not a general CSV parser. No live prices are downloaded.
