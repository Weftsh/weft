# `MinuteReports.tla`

## What it models

The minutes servers send of their apps, one transaction for each report (decision 0054; `record_projects` in
`crates/adapters/postgres/src/metrics.rs`): reports of the same projects at once, each locking the rows it writes and
then the old ones it deletes, whichever server wrote them; one server's report there twice, naming its projects the
other way round; control planes whose clocks differ, so that a row one report writes again is too old for another; a
report stopped at any step and sent again

## What was checked

**Yes**, every CI run that touches a spec: every state of `MinuteReportsMC` (3,363 of them: three reports, two projects,
two stops), with every report kept and every old row gone in the end. Two designs must break, each with reports that
wait for each other: rows written in the order a server names them, and a delete that waits for a row another report is
deleting. `a_report_sent_twice_at_once_is_kept_whole` and `an_old_minute_another_report_is_forgetting_is_left_to_it`
(`crates/adapters/postgres/src/tests_metrics.rs`) hold the code to both
