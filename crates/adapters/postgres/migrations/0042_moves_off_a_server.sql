-- Who drains a server between two of its moves is the newest move booked off it, over or not (decision 0071).
CREATE INDEX moves_off_server ON moves (from_server, booked_at DESC, id DESC);
