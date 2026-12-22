-- Accented letters are stored as one character from now on (see `composed` in src/items.rs). Names that would
-- then be taken twice in a folder get a number, as an upload does.
DO $$
DECLARE
    item record;
    free text;
    n integer;
BEGIN
    FOR item IN SELECT id, owner_id, parent_id, trashed_at, normalize(name) AS name FROM items
        WHERE name IS NOT NFC NORMALIZED ORDER BY created_at, id
    LOOP
        free := item.name;
        n := 0;
        WHILE item.trashed_at IS NULL AND EXISTS (
            SELECT 1 FROM items WHERE owner_id = item.owner_id AND (parent_id = item.parent_id OR (parent_id IS NULL AND item.parent_id IS NULL))
                AND lower(name) = lower(free) AND trashed_at IS NULL AND id <> item.id
        ) LOOP
            n := n + 1;
            free := CASE WHEN item.name ~ '^.+\.[^.]*$' THEN regexp_replace(item.name, '(\.[^.]*)$', ' (' || n || ')\1')
                ELSE item.name || ' (' || n || ')' END;
        END LOOP;
        UPDATE items SET name = free WHERE id = item.id;
    END LOOP;
END $$;

UPDATE uploads SET name = normalize(name) WHERE name IS NOT NFC NORMALIZED;
UPDATE versions SET original_name = normalize(original_name) WHERE original_name IS NOT NFC NORMALIZED;
