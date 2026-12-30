//! One backup or restore as the thread that does it knows it, and how far its command is (`Command`).

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use weft_contracts::{AgentBucket, AgentService};
use weft_domain::ObjectKey;

use super::Services;
use super::backing_up::Dump;
use super::restarting::{quoted, said_with};
use super::work::END_CAME;
use crate::apps::Apps;
use crate::shelf::Opener;

/// How far a work's command is, or the start that a restore makes in place of one (`starting_anew`). Whoever stops the
/// work and the thread that does it agree on it here: what was yet to begin then never does.
#[derive(Debug, Default)]
pub(super) struct Command(Mutex<CommandIs>);

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum CommandIs {
    #[default]
    ToBegin,
    /// It may begin once the service's own thread lets it.
    Asks,
    Running,
    /// It runs, and is to stop.
    LetGo,
    Over,
}

impl Command {
    fn held(&self) -> MutexGuard<'_, CommandIs> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn goes(&self, from: CommandIs, to: CommandIs) -> bool {
        let mut is = self.held();
        let may = *is == from;
        if may {
            *is = to;
        }
        may
    }

    /// Whether it may begin now, and so has.
    pub(super) fn begins(&self) -> bool {
        self.goes(CommandIs::ToBegin, CommandIs::Running)
    }

    /// Asks the service's own thread whether it may begin, and waits for the answer: from then on that thread leaves the
    /// service alone.
    pub(super) fn asks(&self) -> bool {
        self.goes(CommandIs::ToBegin, CommandIs::Asks);
        while *self.held() == CommandIs::Asks {
            std::thread::sleep(Duration::from_millis(20));
        }
        *self.held() == CommandIs::Running
    }

    /// Lets one that asks begin. Whether one did.
    pub(super) fn lets_begin(&self) -> bool {
        self.goes(CommandIs::Asks, CommandIs::Running)
    }

    pub(super) fn ended(&self) {
        *self.held() = CommandIs::Over;
    }

    pub(super) fn is_over(&self) -> bool {
        *self.held() == CommandIs::Over
    }

    pub(super) fn is_let_go(&self) -> bool {
        *self.held() == CommandIs::LetGo
    }

    /// Has one that is yet to begin never do so. Whether it runs now.
    pub(super) fn let_go(&self) -> bool {
        let mut is = self.held();
        *is = match *is {
            CommandIs::Running | CommandIs::LetGo => CommandIs::LetGo,
            CommandIs::ToBegin | CommandIs::Asks | CommandIs::Over => CommandIs::Over,
        };
        *is == CommandIs::LetGo
    }
}

/// One work, as the thread that does it knows it. What does the work takes it whole, so its dump is off the disk before
/// anybody can be told how the work ended.
pub(super) struct Doing {
    pub(super) service: AgentService,
    pub(super) bucket: AgentBucket,
    pub(super) object: ObjectKey,
    /// Its command, with the dump's path in it.
    pub(super) words: Vec<String>,
    /// How long the command may run, from when the work begins.
    pub(super) limit: Duration,
    pub(super) dump: Dump,
    pub(super) command: Arc<Command>,
    pub(super) apps: Arc<Apps>,
    pub(super) services: Arc<Services>,
    pub(super) buckets: Opener,
}

impl Doing {
    /// Whether its command may begin now, and so has: never once the work was let go of.
    pub(super) fn begins(&self) -> bool {
        self.command.begins()
    }

    /// The same for a start in place of a command, once the service's own thread lets it.
    pub(super) fn may_begin(&self) -> bool {
        self.command.asks()
    }

    pub(super) fn is_let_go(&self) -> bool {
        self.command.is_let_go()
    }

    /// Runs its command, which has begun, for at most `limit`.
    pub(super) fn ran(&self, limit: Duration) -> Result<(), String> {
        let ran = self.apps.runtime().run_in(&self.service.id, &self.words, limit);
        self.command.ended();
        let ran = ran.map_err(|e| e.to_string())?;
        if ran.timed_out {
            return Err(END_CAME.to_owned());
        }
        if !ran.succeeded {
            let how = ran
                .exit_code
                .map_or_else(|| "was killed".to_owned(), |code| format!("exited with code {code}"));
            return Err(said_with(format!("its command {how}"), &quoted(&self.service, ran.output_tail)));
        }
        Ok(())
    }
}
