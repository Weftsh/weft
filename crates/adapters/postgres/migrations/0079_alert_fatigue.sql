-- Alert email fatigue (decision 0196): when a connection incident was last mailed, for the flap cooldown.
CREATE TABLE alert_incidents (
    team text NOT NULL,
    incident_key text NOT NULL,
    mailed_at bigint NOT NULL,
    PRIMARY KEY (team, incident_key)
);
