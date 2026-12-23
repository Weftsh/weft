-- Whether an app has rested before the autoscaler moves it to even two servers out is said by its newest move, over or not
-- (decision 0246), which is asked at a look for each app that would go. Only added to.
CREATE INDEX moves_of_app ON moves (project, environment, booked_at DESC, id DESC);
