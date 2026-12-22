//! What the agent is about to keep in the team's bucket, sealed by the control plane (decision 0227).

use weft_contracts::ApiError;
use weft_contracts::seals::{SEAL_ROUTE, Seal, SealRequest};
use weft_domain::kept::{Contents, KeptObject};

use super::Client;

impl Client {
    /// The control plane's seal of `object`, holding `contents`, which `job` made where it is named.
    pub(crate) fn seal(
        &self,
        object: &KeptObject,
        contents: &Contents,
        job: Option<&str>,
    ) -> Result<Seal, ApiError> {
        let asked = SealRequest {
            server: self.server.as_str().into(),
            job: job.map(Into::into),
            object: object.key().as_str().into(),
            sha256: contents.sha256().into(),
            bytes: contents.bytes(),
        };
        self.post(SEAL_ROUTE.1, &asked)
    }
}
