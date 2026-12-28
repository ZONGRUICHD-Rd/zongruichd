-- Version 4: what the owner did on GitHub lately, as GitHub last told it.
CREATE TABLE github_activity (
    login VARCHAR(39) NOT NULL,
    kind VARCHAR(8) NOT NULL CHECK (kind IN ('star', 'fork', 'create', 'push')),
    -- Of a fork, the repository it was made from.
    repo VARCHAR(140) NOT NULL,
    -- Where on GitHub it leads; of a fork, the fork itself.
    page VARCHAR(140) NOT NULL,
    happened_at DATETIME NOT NULL,
    PRIMARY KEY (kind, page)
);
