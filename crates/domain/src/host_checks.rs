//! What a server is looked over for (`hygiene`): its names, which the crate exports with the rest of its own (`lib.rs`).

pub use crate::disk_floor::{DiskUse, Percent};
pub use crate::hygiene::{
    CveSummary, FRESH_MS as HYGIENE_FRESH_MS, HygieneBody, HygieneCheck, HygieneStanding, ServerHygiene,
    SshGuard, TLS_ATTENTION_DAYS, UnattendedStanding,
};
pub use crate::hygiene_apt::{apt_reads, apt_upgrades_itself};
pub use crate::hygiene_parse::{
    HostFile, apt_check, cert_days_left, nft_has_table, reboot_required, ufw_active, unattended_standing,
    updates_available,
};
pub use crate::hygiene_sshd::sshd_takes_passwords;
