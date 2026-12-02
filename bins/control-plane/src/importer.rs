//! The importer as the control plane holds it: whichever adapter it was given, behind one object-safe trait.

use std::future::Future;
use std::pin::Pin;

use weft_ports::{ImportError, ImportedProject, Importer};

pub trait ImportFrom: Send + Sync {
    fn read<'a>(
        &'a self,
        token: &'a str,
        team: Option<&'a str>,
        project: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<ImportedProject, ImportError>> + Send + 'a>>;
}

impl<T: Importer> ImportFrom for T {
    fn read<'a>(
        &'a self,
        token: &'a str,
        team: Option<&'a str>,
        project: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<ImportedProject, ImportError>> + Send + 'a>> {
        Box::pin(Importer::read(self, token, team, project))
    }
}
