# `LogBatches.tla`

## What it models

The log lines servers send, one transaction for each batch (decisions 0008 and 0053; `append_projects` in
`crates/adapters/postgres/src/logs.rs`): batches of the same projects at once, each adding its lines and then taking
what is past the newest of each project and of each build, and naming them the other way round; a batch stopped at any
step and sent again; one more batch once the others are kept

## What was checked

**Yes**, every CI run that touches a spec: every state of `LogBatchesMC` (16,336 of them: three batches, two streams,
one stop), with every batch kept, the newest lines of each stream there throughout, and nothing past them left by the
last batch. Three designs must break: a delete that waits for a line another batch is taking (they wait for each other),
one count for all the streams a batch names (a loud one takes the lines of a quiet one), and lines kept one by one, not
with their batch (sent again, they are there twice). `crates/adapters/postgres/src/tests_logs.rs` holds the code to the
first and the last, and `drops_the_oldest_lines_of_each_project_by_itself`, in every store's contract, to the second
