PRAGMA application_id=1347371570;
PRAGMA user_version=1;
CREATE TABLE records(
    kind TEXT NOT NULL, id TEXT NOT NULL, name TEXT NOT NULL COLLATE NOCASE,
    data TEXT NOT NULL CHECK(json_valid(data)), PRIMARY KEY(kind,id)
) STRICT;
CREATE INDEX by_name ON records(kind,name);
CREATE TABLE pools(base TEXT PRIMARY KEY, pool INTEGER NOT NULL) STRICT;
CREATE TABLE affixes(
    pool INTEGER NOT NULL, kind TEXT NOT NULL, family TEXT NOT NULL,
    id TEXT NOT NULL, level INTEGER NOT NULL, tier INTEGER NOT NULL
) STRICT;
CREATE INDEX by_pool ON affixes(pool,level);
CREATE VIEW craftable AS
    SELECT r.name, json_extract(r.data,'$.item_class') AS class,
        min(coalesce(json_extract(r.data,'$.drop_level'),1)) AS drop_level
    FROM records r JOIN pools p ON p.base=r.id
    WHERE r.kind='base' AND r.name!=''
        AND coalesce(json_extract(r.data,'$.release_state'),'released')='released'
        AND json_extract(r.data,'$.item_class') NOT IN ('HiddenItem','QuestItem')
        AND EXISTS(SELECT 1 FROM affixes a WHERE a.pool=p.pool AND a.level<=100)
    GROUP BY r.name,class;
