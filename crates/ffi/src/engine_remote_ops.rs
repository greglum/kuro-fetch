//! Hosted Notion and Linear connectors: sign-in, API key, disconnect, database choice, and pull.

use std::sync::Arc;

use crate::KuroEngine;
use crate::types_connectors::FfiMcpPullResult;
use crate::types_core::KuroFfiError;
use crate::types_remote::{
    FfiRemoteConnectorStatus, FfiRemoteDatabaseOption, FfiRemoteDisconnectResult, FfiSecretVault,
    VaultBridge,
};

#[uniffi::export]
impl KuroEngine {
    pub fn set_secret_vault(&self, vault: Arc<dyn FfiSecretVault>) {
        self.runtime.set_secret_vault(Arc::new(VaultBridge(vault)));
    }

    pub fn remote_connector_statuses(&self) -> Result<Vec<FfiRemoteConnectorStatus>, KuroFfiError> {
        Ok(self
            .runtime
            .remote_connector_statuses()?
            .into_iter()
            .map(Into::into)
            .collect())
    }

    /// Returns the sign-in page to open in the browser.
    pub fn begin_remote_sign_in(
        &self,
        ticket_seq: u64,
        service: String,
    ) -> Result<String, KuroFfiError> {
        Ok(self.runtime.begin_remote_sign_in(ticket_seq, &service)?)
    }

    /// Blocks until the browser returns (or the run is cancelled), then saves the sign-in.
    pub fn finish_remote_sign_in(
        &self,
        ticket_seq: u64,
        service: String,
    ) -> Result<FfiRemoteConnectorStatus, KuroFfiError> {
        Ok(self
            .runtime
            .finish_remote_sign_in(ticket_seq, &service)?
            .into())
    }

    pub fn connect_remote_api_key(
        &self,
        ticket_seq: u64,
        service: String,
        api_key: String,
    ) -> Result<FfiRemoteConnectorStatus, KuroFfiError> {
        Ok(self
            .runtime
            .connect_remote_api_key(ticket_seq, &service, &api_key)?
            .into())
    }

    pub fn disconnect_remote(
        &self,
        service: String,
    ) -> Result<FfiRemoteDisconnectResult, KuroFfiError> {
        Ok(self.runtime.disconnect_remote(&service)?.into())
    }

    pub fn list_notion_databases(
        &self,
        ticket_seq: u64,
        query: String,
    ) -> Result<Vec<FfiRemoteDatabaseOption>, KuroFfiError> {
        Ok(self
            .runtime
            .list_notion_databases(ticket_seq, &query)?
            .into_iter()
            .map(Into::into)
            .collect())
    }

    pub fn choose_notion_database(
        &self,
        url: String,
        title: String,
    ) -> Result<FfiRemoteConnectorStatus, KuroFfiError> {
        Ok(self.runtime.choose_notion_database(&url, &title)?.into())
    }

    pub fn pull_remote_tasks(
        &self,
        ticket_seq: u64,
        service: String,
    ) -> Result<FfiMcpPullResult, KuroFfiError> {
        Ok(self.runtime.pull_remote_tasks(ticket_seq, &service)?.into())
    }
}
