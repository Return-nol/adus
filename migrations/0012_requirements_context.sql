ALTER TABLE settings ADD COLUMN requirements_context boolean NOT NULL DEFAULT true;

CREATE TABLE requirement_briefs (
    connection_id uuid NOT NULL REFERENCES connections(id) ON DELETE CASCADE,
    content_sha256 text NOT NULL,
    brief text NOT NULL,
    model text NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (connection_id, content_sha256)
);
