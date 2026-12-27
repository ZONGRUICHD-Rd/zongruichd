-- Tables of zongruichd.cn. Times are UTC text: YYYY-MM-DD HH:MM:SS.ffffff

CREATE TABLE admin_sessions (
    token_hash VARCHAR(64) NOT NULL,
    csrf_hash VARCHAR(64) NOT NULL,
    user_id INTEGER NOT NULL,
    expires_at DATETIME NOT NULL,
    created_at DATETIME NOT NULL,
    last_seen_at DATETIME NOT NULL,
    PRIMARY KEY (token_hash),
    FOREIGN KEY(user_id) REFERENCES admin_users (id) ON DELETE CASCADE
);

CREATE TABLE admin_users (
    id INTEGER NOT NULL,
    username VARCHAR(64) NOT NULL,
    password_hash VARCHAR(255),
    totp_secret VARCHAR(64),
    totp_last_step BIGINT DEFAULT '0' NOT NULL,
    recovery_codes_json TEXT DEFAULT '[]' NOT NULL,
    setup_token_hash VARCHAR(64),
    setup_expires_at DATETIME,
    password_changed_at DATETIME,
    created_at DATETIME NOT NULL,
    updated_at DATETIME NOT NULL,
    PRIMARY KEY (id),
    UNIQUE (username)
);

CREATE TABLE article_readers (
    article_id VARCHAR(36) NOT NULL,
    visitor_hash VARCHAR(64) NOT NULL,
    PRIMARY KEY (article_id, visitor_hash),
    FOREIGN KEY(article_id) REFERENCES articles (id) ON DELETE CASCADE
);

CREATE TABLE article_revisions (
    id INTEGER NOT NULL,
    article_id VARCHAR(36) NOT NULL,
    revision INTEGER NOT NULL,
    snapshot_json TEXT NOT NULL,
    reason VARCHAR(24) NOT NULL,
    created_at DATETIME NOT NULL,
    PRIMARY KEY (id),
    FOREIGN KEY(article_id) REFERENCES articles (id) ON DELETE CASCADE,
    CONSTRAINT uq_article_revision UNIQUE (article_id, revision)
);

CREATE TABLE article_tags (
    article_id VARCHAR(36) NOT NULL,
    tag_id INTEGER NOT NULL,
    PRIMARY KEY (article_id, tag_id),
    FOREIGN KEY(article_id) REFERENCES articles (id) ON DELETE CASCADE,
    FOREIGN KEY(tag_id) REFERENCES tags (id) ON DELETE CASCADE
);

CREATE TABLE articles (
    id VARCHAR(36) NOT NULL,
    slug VARCHAR(160) NOT NULL,
    status VARCHAR(16) NOT NULL,
    title VARCHAR(200) NOT NULL,
    summary VARCHAR(500) NOT NULL,
    cover_media_id VARCHAR(36),
    content_json TEXT NOT NULL,
    content_html TEXT NOT NULL,
    content_text TEXT NOT NULL,
    reading_minutes INTEGER NOT NULL,
    revision INTEGER NOT NULL,
    published_at DATETIME,
    scheduled_at DATETIME,
    created_at DATETIME NOT NULL,
    updated_at DATETIME NOT NULL,
    writing_mode VARCHAR(16) DEFAULT 'horizontal' NOT NULL,
    content_language VARCHAR(16) DEFAULT 'zh-CN' NOT NULL,
    is_pinned BOOLEAN DEFAULT 0 NOT NULL,
    PRIMARY KEY (id),
    FOREIGN KEY(cover_media_id) REFERENCES media (id) ON DELETE SET NULL,
    UNIQUE (slug)
);

CREATE TABLE audit_logs (
    id INTEGER NOT NULL,
    action VARCHAR(64) NOT NULL,
    entity_type VARCHAR(32) NOT NULL,
    entity_id VARCHAR(64),
    details_json TEXT NOT NULL,
    created_at DATETIME NOT NULL,
    PRIMARY KEY (id)
);

CREATE TABLE comments (
    id VARCHAR(36) NOT NULL,
    article_id VARCHAR(36) NOT NULL,
    parent_id VARCHAR(36),
    nickname VARCHAR(24) NOT NULL,
    body TEXT NOT NULL,
    status VARCHAR(16) NOT NULL,
    source_hash VARCHAR(64),
    created_at DATETIME NOT NULL,
    updated_at DATETIME NOT NULL,
    PRIMARY KEY (id),
    FOREIGN KEY(article_id) REFERENCES articles (id) ON DELETE CASCADE,
    FOREIGN KEY(parent_id) REFERENCES comments (id) ON DELETE CASCADE
);

CREATE TABLE gallery_images (
    id VARCHAR(36) NOT NULL,
    media_id VARCHAR(36) NOT NULL,
    title VARCHAR(200) NOT NULL,
    caption VARCHAR(2000) NOT NULL,
    alt_text VARCHAR(300) NOT NULL,
    sort_order INTEGER NOT NULL,
    status VARCHAR(16) NOT NULL,
    published_at DATETIME,
    archived_at DATETIME,
    created_at DATETIME NOT NULL,
    updated_at DATETIME NOT NULL,
    PRIMARY KEY (id),
    CONSTRAINT ck_gallery_images_status CHECK (status IN ('draft', 'published', 'archived')),
    CONSTRAINT ck_gallery_images_sort_order CHECK (sort_order >= 0),
    FOREIGN KEY(media_id) REFERENCES media (id) ON DELETE RESTRICT,
    CONSTRAINT uq_gallery_images_media_id UNIQUE (media_id)
);

CREATE TABLE login_attempts (
    id INTEGER NOT NULL,
    source_hash VARCHAR(64) NOT NULL,
    succeeded BOOLEAN NOT NULL,
    created_at DATETIME NOT NULL,
    PRIMARY KEY (id)
);

CREATE TABLE media (
    id VARCHAR(36) NOT NULL,
    path VARCHAR(255) NOT NULL,
    mime_type VARCHAR(64) NOT NULL,
    width INTEGER NOT NULL,
    height INTEGER NOT NULL,
    size_bytes INTEGER NOT NULL,
    sha256 VARCHAR(64) NOT NULL,
    created_at DATETIME NOT NULL,
    PRIMARY KEY (id),
    UNIQUE (path)
);

CREATE TABLE projects (
    id VARCHAR(36) NOT NULL,
    slug VARCHAR(160) NOT NULL,
    status VARCHAR(16) NOT NULL,
    sort_order INTEGER NOT NULL,
    title VARCHAR(200) NOT NULL,
    kicker VARCHAR(120) NOT NULL,
    summary VARCHAR(500) NOT NULL,
    state_label VARCHAR(120) NOT NULL,
    cover_url VARCHAR(500) NOT NULL,
    repository_url VARCHAR(500) NOT NULL,
    facts_json TEXT NOT NULL,
    stack_json TEXT NOT NULL,
    content_json TEXT NOT NULL,
    content_html TEXT NOT NULL,
    created_at DATETIME NOT NULL,
    updated_at DATETIME NOT NULL,
    PRIMARY KEY (id),
    CONSTRAINT ck_projects_status CHECK (status IN ('draft', 'published'))
);

CREATE TABLE site_profile (
    id INTEGER NOT NULL,
    bio TEXT NOT NULL,
    updated_at DATETIME NOT NULL,
    theme_color VARCHAR(7) DEFAULT '#d98aa4' NOT NULL,
    content_json TEXT DEFAULT '{}' NOT NULL,
    PRIMARY KEY (id),
    CONSTRAINT ck_site_profile_singleton CHECK (id = 1)
);

CREATE TABLE site_visitors (
    visitor_hash VARCHAR(64) NOT NULL,
    PRIMARY KEY (visitor_hash)
);

CREATE TABLE slug_redirects (
    old_slug VARCHAR(160) NOT NULL,
    article_id VARCHAR(36) NOT NULL,
    created_at DATETIME NOT NULL,
    PRIMARY KEY (old_slug),
    FOREIGN KEY(article_id) REFERENCES articles (id) ON DELETE CASCADE
);

CREATE TABLE tags (
    id INTEGER NOT NULL,
    name VARCHAR(50) NOT NULL,
    slug VARCHAR(64) NOT NULL,
    PRIMARY KEY (id),
    UNIQUE (name)
);

CREATE INDEX ix_admin_sessions_expires_at ON admin_sessions (expires_at);
CREATE INDEX ix_admin_sessions_user_id ON admin_sessions (user_id);
CREATE INDEX ix_admin_users_setup_token_hash ON admin_users (setup_token_hash);
CREATE INDEX ix_article_revisions_article_id ON article_revisions (article_id);
CREATE INDEX ix_articles_scheduled ON articles (status, scheduled_at);
CREATE UNIQUE INDEX ix_articles_slug ON articles (slug);
CREATE INDEX ix_articles_status ON articles (status);
CREATE INDEX ix_articles_status_pinned_published ON articles (status, is_pinned, published_at, id);
CREATE INDEX ix_articles_status_published ON articles (status, published_at);
CREATE INDEX ix_audit_logs_action ON audit_logs (action);
CREATE INDEX ix_audit_logs_created_at ON audit_logs (created_at);
CREATE INDEX ix_comments_article_created ON comments (article_id, created_at);
CREATE INDEX ix_comments_article_id ON comments (article_id);
CREATE INDEX ix_comments_parent_id ON comments (parent_id);
CREATE INDEX ix_comments_source_created ON comments (source_hash, created_at);
CREATE INDEX ix_comments_status ON comments (status);
CREATE INDEX ix_gallery_images_media_id ON gallery_images (media_id);
CREATE INDEX ix_gallery_images_status ON gallery_images (status);
CREATE INDEX ix_gallery_images_status_order ON gallery_images (status, sort_order, published_at);
CREATE INDEX ix_login_attempts_created_at ON login_attempts (created_at);
CREATE INDEX ix_login_attempts_source_created ON login_attempts (source_hash, created_at);
CREATE UNIQUE INDEX ix_media_sha256 ON media (sha256);
CREATE UNIQUE INDEX ix_projects_slug ON projects (slug);
CREATE INDEX ix_projects_status_order ON projects (status, sort_order);
CREATE INDEX ix_slug_redirects_article_id ON slug_redirects (article_id);
CREATE UNIQUE INDEX ix_tags_slug ON tags (slug);
