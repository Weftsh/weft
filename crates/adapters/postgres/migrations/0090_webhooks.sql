-- Outbound Standard Webhooks (decision 0209).
CREATE TABLE webhook_endpoints (
    id text PRIMARY KEY,
    team text NOT NULL,
    url text NOT NULL,
    events text[] NOT NULL,
    enabled boolean NOT NULL DEFAULT true,
    sealed_secret bytea NOT NULL,
    created_at bigint NOT NULL,
    updated_at bigint NOT NULL
);
CREATE INDEX webhook_endpoints_team ON webhook_endpoints (team);

CREATE TABLE webhook_deliveries (
    id bigserial PRIMARY KEY,
    endpoint_id text NOT NULL REFERENCES webhook_endpoints(id) ON DELETE CASCADE,
    team text NOT NULL,
    event text NOT NULL,
    msg_id text NOT NULL,
    payload text NOT NULL,
    status text NOT NULL,
    tries integer NOT NULL DEFAULT 0,
    due bigint NOT NULL,
    last_status_code integer,
    last_error text,
    created_at bigint NOT NULL,
    delivered_at bigint,
    lease_until bigint NOT NULL DEFAULT 0
);
CREATE INDEX webhook_deliveries_due ON webhook_deliveries (due) WHERE status IN ('pending', 'failed', 'delivering');
CREATE INDEX webhook_deliveries_endpoint ON webhook_deliveries (team, endpoint_id, id DESC);
