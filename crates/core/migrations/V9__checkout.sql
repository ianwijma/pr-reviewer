-- M8 checkout mode: the local clone a watched repo is mapped to.

ALTER TABLE watched_repo ADD COLUMN checkout_path TEXT;
