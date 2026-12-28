-- Version 3: the status page.

CREATE TABLE monitors (
    id VARCHAR(36) NOT NULL,
    sort_order INTEGER NOT NULL,
    name VARCHAR(60) NOT NULL,
    group_name VARCHAR(60) NOT NULL,
    kind VARCHAR(8) NOT NULL,
    target VARCHAR(300) NOT NULL,
    expect VARCHAR(60) NOT NULL,
    is_public BOOLEAN NOT NULL,
    translations_json TEXT NOT NULL,
    -- The last check; nothing before the first one.
    is_up BOOLEAN,
    latency_ms INTEGER,
    error VARCHAR(60) DEFAULT '' NOT NULL,
    checked_at DATETIME,
    created_at DATETIME NOT NULL,
    updated_at DATETIME NOT NULL,
    PRIMARY KEY (id),
    CONSTRAINT ck_monitors_kind CHECK (kind IN ('http', 'tcp', 'unit'))
);

-- A day is one in China, like every date on the site.
CREATE TABLE monitor_days (
    monitor_id VARCHAR(36) NOT NULL,
    day VARCHAR(10) NOT NULL,
    checks INTEGER NOT NULL,
    failures INTEGER NOT NULL,
    PRIMARY KEY (monitor_id, day),
    FOREIGN KEY(monitor_id) REFERENCES monitors (id) ON DELETE CASCADE
);

CREATE TABLE monitor_outages (
    id INTEGER NOT NULL,
    monitor_id VARCHAR(36) NOT NULL,
    started_at DATETIME NOT NULL,
    ended_at DATETIME,
    PRIMARY KEY (id),
    FOREIGN KEY(monitor_id) REFERENCES monitors (id) ON DELETE CASCADE
);

CREATE INDEX ix_monitor_outages_monitor ON monitor_outages (monitor_id, ended_at);
