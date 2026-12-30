# `SshGuardChoice.tla`

## What it models

Root's command `weft-ssh-guard on` or `off` (decision 2042; `bins/agent/src/ssh_guard_command.rs`): it writes the choice
file and waits for the report of the runtime service, which reads that file in each look, brings its firewall table in line
and then writes its report (`Guard::look` in `bins/agent/src/ssh_guard.rs`). Two people may run the command at once, the
service may be stopped between any two of its steps, and the firewall may refuse. The report stays where it is meanwhile, so
one that says "on" may be from before the choice.

## What was checked

**Yes**, every CI run that touches a spec: every state of `SshGuardChoiceMC` (84,740 of them), with liveness: two runs of
the command, of the same word or of both, on a server whose choice was on, off or never made, with a report left from before
or none, and a service that is stopped once or a firewall that refuses once. Five naive versions must break.

## What `SshGuardChoice` claims

- `SaysOnlyWhatWorked`: a run says that its word is at work only once a look that read its choice, or one that came after
  it, had put that word to work.
- `IsWhole`: whoever reads the choice file finds no file, or a whole one.
- `WritesItsWord`: once a run waits for the service, its own word has been in the file.
- `NoneFails`: no run fails because another is under way.
- `EachEnds`: every run comes to an end.
- `IsFollowed`: in the end the firewall is as the last choice says, and stays so.

`SshGuardChoiceMC.must-fail.cfg` believes any report that says its word, `must-fail-began` one from since the run began, and
`must-fail-same` one of the same time as the choice: each may be of a look that read the file before. Under `must-fail-early`
the service reports before the firewall has it. Under `must-fail-shared` every run writes the new file under one name, as
`put` in `bins/agent/src/ssh_keys_only_command.rs` did: one run puts another's file, still empty, in the choice's place, and
the other then finds none to put there. The test `a_file_written_by_several_at_once_is_whole_all_the_while_and_none_of_them_fails`
holds the code to that.

Taken as given: the clock is not set back while a run waits. A run believes no report from a time still to come, so what an
earlier clock left ahead of now does not count either. Not modelled: that the fifteen seconds are enough. A run may give up
at any time, and then says only that the choice is written; the scenarios of `specs/features/ssh-guard.feature` see it say
"on" and "off".
