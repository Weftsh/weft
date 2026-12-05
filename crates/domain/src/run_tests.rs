use super::{InvalidCommand, LONGEST_COMMAND, RunCommand, RunEnd, RunState};
use crate::{JobState, ServerId, Timestamp};

/// The job state a run's end is kept as, the way the queue finishes it.
fn kept(end: &RunEnd) -> JobState {
    match end.outcome() {
        Ok(()) => JobState::Succeeded,
        Err(reason) => JobState::Failed { reason },
    }
}

#[test]
fn reads_back_every_exit_code_a_run_ended_with() {
    for code in [0, 1, 2, 3, 127, 130, 137, 255, -1, i32::MIN, i32::MAX] {
        let end = RunEnd::Exited(code);
        assert_eq!(RunState::of(&kept(&end)), RunState::Ended(end.clone()), "{code}");
        assert_eq!(end.exit_code(), Some(code));
    }
}

#[test]
fn says_the_exit_code_in_the_reason_a_failed_run_is_kept_with() {
    assert_eq!(RunEnd::Exited(3).outcome(), Err("the command exited with code 3".to_owned()));
    assert_eq!(RunEnd::Exited(0).outcome(), Ok(()));
}

#[test]
fn reads_a_run_stopped_before_its_end_as_stopped_with_why() {
    for why in [
        "the command ran out of time after 30 minutes and was stopped",
        "the server stopped responding on every attempt",
        "the command exited with code three",
        "the command exited with code ",
    ] {
        let end = RunEnd::Stopped(why.to_owned());
        assert_eq!(RunState::of(&kept(&end)), RunState::Ended(end.clone()), "{why}");
        assert_eq!(end.exit_code(), None);
        assert!(!end.succeeded());
    }
}

#[test]
fn says_how_far_a_run_has_got_in_the_apis_words() {
    let leased =
        JobState::Leased { server: ServerId::parse("srv_1").unwrap(), until: Timestamp::from_millis(9) };
    let words = [
        (JobState::Queued, "queued"),
        (leased, "running"),
        (JobState::Succeeded, "succeeded"),
        (JobState::Failed { reason: "the command exited with code 1".to_owned() }, "failed"),
    ];
    for (state, word) in words {
        assert_eq!(RunState::of(&state).as_str(), word);
    }
}

#[test]
fn takes_any_command_a_shell_does_up_to_its_length() {
    for command in ["node scripts/migrate.js", "npx prisma migrate deploy && echo done", "echo 'one\ntwo'"] {
        assert_eq!(RunCommand::parse(command).unwrap().as_str(), command);
    }
    assert!(RunCommand::parse(&"x".repeat(LONGEST_COMMAND)).is_ok());
}

#[test]
fn refuses_no_command_a_long_one_and_one_with_a_nul() {
    assert_eq!(RunCommand::parse(""), Err(InvalidCommand::Empty));
    assert_eq!(RunCommand::parse("  \n "), Err(InvalidCommand::Empty));
    assert_eq!(
        RunCommand::parse(&"x".repeat(LONGEST_COMMAND + 1)),
        Err(InvalidCommand::TooLong(LONGEST_COMMAND + 1))
    );
    assert_eq!(RunCommand::parse("echo a\0b"), Err(InvalidCommand::Nul));
}
