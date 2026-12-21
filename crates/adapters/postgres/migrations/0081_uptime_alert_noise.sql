-- App-level uptime alert noise (decision 0197): team defaults, per-project overrides and mute,
-- and whether production has answered at least once (baseline for mailing).
CREATE TABLE team_alert_settings (
    team text PRIMARY KEY,
    downtime_alert_delay_seconds integer NOT NULL DEFAULT 300,
    pause_alerts_during_deploy boolean NOT NULL DEFAULT true
);

ALTER TABLE projects
    ADD COLUMN uptime_alerts_enabled boolean NOT NULL DEFAULT true,
    ADD COLUMN uptime_recovery_alerts boolean NOT NULL DEFAULT true,
    ADD COLUMN downtime_alert_delay_seconds integer NULL,
    ADD COLUMN pause_alerts_during_deploy boolean NULL;

ALTER TABLE uptime_standing
    ADD COLUMN ever_healthy boolean NOT NULL DEFAULT true;
