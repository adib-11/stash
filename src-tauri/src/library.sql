-- Compact projection for navigation. Keep thumbnails and vectors out of scans.
CREATE VIEW library_metadata AS
WITH fields AS (
    SELECT id, stage, due, note, thumb<>'' AS picture,
        json_extract(data,'$.kind') AS kind,
        json_extract(data,'$.favorite')=1 AS favorite,
        json_extract(data,'$.collection') AS folder,
        json_extract(data,'$.category') AS topic,
        coalesce(json_extract(data,'$.title'),'')<>'' AS title,
        coalesce(json_extract(data,'$.description'),'')<>'' AS description,
        coalesce(json_extract(data,'$.summary'),'')<>'' AS summary,
        json_extract(data,'$.previewAttempt') IS NULL AS untried
    FROM links
)
SELECT id, kind, favorite, folder, topic,
    -- Mirror state() and the UI's exclusion of image-only failures on posts.
    -- 1 = retry even with AI, 2 = retry only while AI is disabled.
    CASE
        WHEN title AND summary AND picture THEN 0
        WHEN stage=0 OR (untried AND (NOT picture OR (NOT summary AND (NOT title OR NOT description))))
            THEN due>0
        WHEN stage=1 OR note='private' THEN 0
        WHEN note IN ('blocked','offline') OR NOT title OR (stage=4 AND NOT summary)
            OR (NOT picture AND coalesce(kind,'')<>'Post')
            THEN CASE WHEN stage<4 THEN 2 ELSE 1 END
        ELSE 0
    END AS retry
FROM fields;

CREATE TABLE cards(
    id INTEGER PRIMARY KEY, kind TEXT, favorite INTEGER, folder TEXT,
    topic TEXT, retry INTEGER, revision INTEGER DEFAULT 1,
    picture_revision INTEGER DEFAULT 1
);
INSERT INTO cards(id,kind,favorite,folder,topic,retry) SELECT * FROM library_metadata;
CREATE INDEX card_kind ON cards(kind,id);
CREATE INDEX card_favorites ON cards(id) WHERE favorite=1;
CREATE INDEX card_folder ON cards(folder,id);
CREATE INDEX card_topic ON cards(topic,id);
CREATE INDEX card_retry ON cards(retry);

CREATE TRIGGER card_insert AFTER INSERT ON links BEGIN
    INSERT INTO cards(id,kind,favorite,folder,topic,retry)
        SELECT * FROM library_metadata WHERE id=new.id;
END;
CREATE TRIGGER card_update AFTER UPDATE OF data,thumb,stage,due,note,vec ON links BEGIN
    UPDATE cards SET (kind,favorite,folder,topic,retry)=(
        SELECT kind,favorite,folder,topic,retry FROM library_metadata WHERE id=new.id
    ), revision=revision+1 WHERE id=new.id;
END;
CREATE TRIGGER picture_update AFTER UPDATE OF thumb ON links BEGIN
    UPDATE cards SET picture_revision=picture_revision+1 WHERE id=new.id;
END;
CREATE TRIGGER card_delete AFTER DELETE ON links BEGIN
    DELETE FROM cards WHERE id=old.id;
END;
DROP INDEX by_kind;
DROP INDEX favorites;
PRAGMA user_version=2;
