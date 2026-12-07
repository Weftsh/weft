use std::process::Command;

fn checkout(branch: &str) {
    // ruleid: shell-script-built-from-values
    Command::new("sh").arg("-c").arg(format!("git checkout {branch}")).status().ok();
    // ruleid: shell-script-built-from-values
    Command::new("sh").args(["-c", &format!("git checkout {branch}")]).status().ok();
    // ok: shell-script-built-from-values
    Command::new("sh").args(["-c", "git checkout \"$0\"", branch]).status().ok();
    // ok: shell-script-built-from-values
    Command::new("git").args(["checkout", branch]).status().ok();
}
