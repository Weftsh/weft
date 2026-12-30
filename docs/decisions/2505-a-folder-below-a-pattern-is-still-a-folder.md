# 2505: A folder below a pattern is still a folder, and a list of deploy paths nobody can read holds up no push

Date: 2026-12-30. Status: accepted. For epic 2504.

## Question

A project's deploy paths are files, folders and patterns (`crates/domain/src/deploy_paths.rs`). A folder means everything
under it, and `*` stays within one folder's name. Two things were open. What does a path that is both mean, such as
`packages/*/src`? And what does a project do with a kept list that its release cannot read, after an operator went back a
release?

## Decision

- **The last name of the path decides.** Without a `*` it names a file or a folder, and a folder means everything under it:
  `packages/*/src` counts `packages/a/src/b/c.ts`. With a `*` the path is matched whole: `packages/*` counts
  `packages/a.ts` and not `packages/a/b.ts`, and `*.json` counts only what is at the top.
- **A list that does not read back whole is taken as empty**, so every push deploys and the project loads. One bad path
  makes the whole list empty. The kept words stay in the database until somebody sets the list again.

Held by `says_whether_a_changed_file_is_on_the_list` and `a_kept_list_nobody_can_read_counts_every_push`
(`deploy_paths_tests.rs`), and by `tests_unreadable.rs` on Postgres.

## The price

After going back a release, a project may show no deploy paths although a later release kept some, and builds more than it has
to until then.

## Not chosen

- **`packages/*/src` matched whole.** It would name only a file called `src`. No push would ever change one, so the project
  would silently never deploy.
- **Everything under whatever a `*` matches.** `*` would then mean the same as `**`.
- **Leaving out only the paths that cannot be read.** What is left could skip a push that the missing path was there for.
