//! The `SealedValues` contract (decision 0176), once for each kind a store keeps:
//! `weft_testkit::sealed_values_contract!(Variables; async fresh(), run)`, or `(Variables; (store, guard))`.
//! The kinds, and how each is written and read through its own store, are `crate::sealed_kinds`.

use weft_ports::{SealedKind, SealedValue, SealedValues};

pub use crate::sealed_kinds::{
    Answers, BackupSecrets, BucketSecrets, CloudTokens, Kind, ServicePasswords, SshKeys, Variables,
    WebhookSecrets,
};

async fn every<K: Kind>(kind: &K, limit: usize) -> Vec<SealedValue> {
    let mut all: Vec<SealedValue> = Vec::new();
    loop {
        let page = kind.store().sealed(K::KIND, all.last().map(|last| &last.at), limit).await.unwrap();
        assert!(page.len() <= limit, "a page of {} where at most {limit} were asked for", page.len());
        let done = page.len() < limit;
        all.extend(page);
        if done {
            return all;
        }
    }
}

async fn the_one<K: Kind>(kind: &K) -> SealedValue {
    let mut all = every(kind, 10).await;
    assert_eq!(all.len(), 1, "{all:?}");
    all.remove(0)
}

pub async fn gives_every_value_a_page_at_a_time<K: Kind>(kind: &K) {
    for n in 1..=5 {
        kind.put(n, &[n, 0, 255, n]).await;
    }
    let all = every(kind, 2).await;
    let mut sealed: Vec<Vec<u8>> = all.iter().map(|value| value.sealed.clone()).collect();
    sealed.sort();
    assert_eq!(sealed, (1..=5).map(|n| vec![n, 0, 255, n]).collect::<Vec<_>>(), "each value once: {all:?}");
    assert!(all.iter().all(|value| value.at.kind() == K::KIND));
    assert_eq!(every(kind, 2).await, all, "the same order every time");
    for other in SealedKind::ALL.into_iter().filter(|other| *other != K::KIND && !K::BESIDE.contains(other)) {
        assert!(kind.store().sealed(other, None, 10).await.unwrap().is_empty(), "{other:?}");
    }
}

pub async fn seals_again_only_what_it_read<K: Kind>(kind: &K) {
    kind.put(1, b"old").await;
    let (_, rest) = kind.read(1).await.unwrap();
    let value = the_one(kind).await;
    assert!(kind.store().reseal(&value, b"new").await.unwrap());
    assert_eq!(kind.read(1).await, Some((b"new".to_vec(), rest)), "the sealed bytes alone changed");
    assert!(!kind.store().reseal(&value, b"newer").await.unwrap(), "it no longer holds what was read");
    assert_eq!(kind.read(1).await.map(|(sealed, _)| sealed), Some(b"new".to_vec()));
}

pub async fn keeps_a_write_made_after_the_read<K: Kind>(kind: &K) {
    kind.put(1, b"old").await;
    let value = the_one(kind).await;
    kind.put(1, b"a person's").await;
    assert!(!kind.store().reseal(&value, b"the pass's").await.unwrap());
    assert_eq!(kind.read(1).await.map(|(sealed, _)| sealed), Some(b"a person's".to_vec()));
}

pub async fn brings_back_nothing_removed_after_the_read<K: Kind>(kind: &K) {
    kind.put(1, b"old").await;
    kind.put(2, b"kept").await;
    let all = every(kind, 10).await;
    let value = all.iter().find(|value| value.sealed == b"old").unwrap();
    kind.remove(1).await;
    assert!(!kind.store().reseal(value, b"new").await.unwrap());
    assert_eq!(kind.read(1).await, None);
    assert_eq!(
        every(kind, 10).await.iter().map(|value| value.sealed.clone()).collect::<Vec<_>>(),
        [b"kept".to_vec()]
    );
}

/// A change to the rest of the row, by someone who read it before the secret was sealed again, leaves the secret.
pub async fn a_metadata_update_keeps_a_resealed_ciphertext<K: Kind>(kind: &K) {
    if !K::HAS_METADATA_UPDATE {
        return;
    }
    kind.put(1, b"old").await;
    let value = the_one(kind).await;
    assert!(kind.store().reseal(&value, b"new").await.unwrap());
    kind.update_metadata(1).await;
    assert_eq!(
        kind.read(1).await.map(|(sealed, _)| sealed),
        Some(b"new".to_vec()),
        "what was sealed again stays, whatever else of the row changes"
    );
}

#[macro_export]
macro_rules! sealed_values_contract {
    ($kind:ident; async $make:expr, $run:path) => {
        $crate::__sealed_values_cases!($kind; async $make, $run; gives_every_value_a_page_at_a_time,
            seals_again_only_what_it_read, keeps_a_write_made_after_the_read,
            brings_back_nothing_removed_after_the_read, a_metadata_update_keeps_a_resealed_ciphertext);
    };
    ($kind:ident; $make:expr) => {
        $crate::__sealed_values_cases!($kind; sync $make; gives_every_value_a_page_at_a_time,
            seals_again_only_what_it_read, keeps_a_write_made_after_the_read,
            brings_back_nothing_removed_after_the_read, a_metadata_update_keeps_a_resealed_ciphertext);
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __sealed_values_cases {
    ($kind:ident; sync $make:expr; $($case:ident),+) => {
        $crate::__paste_sealed_module!($kind {
            $(
                #[test]
                fn $case() {
                    let (store, _guard) = $make;
                    $crate::block_on($crate::sealed_values::$case(&$crate::sealed_values::$kind(&store)));
                }
            )+
        });
    };
    ($kind:ident; async $make:expr, $run:path; $($case:ident),+) => {
        $crate::__paste_sealed_module!($kind {
            $(
                #[test]
                fn $case() {
                    $run(async {
                        let (store, _guard) = $make.await;
                        $crate::sealed_values::$case(&$crate::sealed_values::$kind(&store)).await;
                    });
                }
            )+
        });
    };
}

/// One module per kind, named after it, so a crate can run the contract for several kinds.
#[doc(hidden)]
#[macro_export]
macro_rules! __paste_sealed_module {
    (Variables { $($cases:tt)* }) => { mod sealed_variables_contract { #[allow(unused_imports)] use super::*; $($cases)* } };
    (SshKeys { $($cases:tt)* }) => { mod sealed_ssh_keys_contract { #[allow(unused_imports)] use super::*; $($cases)* } };
    (CloudTokens { $($cases:tt)* }) => { mod sealed_cloud_tokens_contract { #[allow(unused_imports)] use super::*; $($cases)* } };
    (BucketSecrets { $($cases:tt)* }) => { mod sealed_bucket_secrets_contract { #[allow(unused_imports)] use super::*; $($cases)* } };
    (ServicePasswords { $($cases:tt)* }) => { mod sealed_service_passwords_contract { #[allow(unused_imports)] use super::*; $($cases)* } };
    (BackupSecrets { $($cases:tt)* }) => { mod sealed_backup_secrets_contract { #[allow(unused_imports)] use super::*; $($cases)* } };
    (Answers { $($cases:tt)* }) => { mod sealed_answers_contract { #[allow(unused_imports)] use super::*; $($cases)* } };
    (WebhookSecrets { $($cases:tt)* }) => { mod sealed_webhook_secrets_contract { #[allow(unused_imports)] use super::*; $($cases)* } };
}
