//! Operator read/control and OperatorWrite requests: local IPC or the WSL bridge.
use precept_core::operator::Mutation;
use precept_ui_core::operator::Review;
use serde_json::Value;

/// Stable UI error vocabulary for daemon results; shared by the local client
/// and the WSL bridge helper so both targets report identically.
pub fn operator_error(e: precept_ipc::Error) -> &'static str {
    match e {
        precept_ipc::Error::Busy => "Busy",
        precept_ipc::Error::Capacity => "Capacity",
        precept_ipc::Error::Conflict => "Conflict",
        precept_ipc::Error::OutcomeUnknown => "OutcomeUnknown",
        precept_ipc::Error::Unauthorized | precept_ipc::Error::UnsafeRuntime => "Unauthorized",
        precept_ipc::Error::RestartRequired => "RestartRequired",
        precept_ipc::Error::StaleGeneration => "StaleGeneration",
        precept_ipc::Error::OwnerMismatch => "OwnerMismatch",
        precept_ipc::Error::IdempotencyConflict => "IdempotencyConflict",
        precept_ipc::Error::InvalidRequest => "InvalidRequest",
        precept_ipc::Error::InvalidTransition => "InvalidTransition",
        precept_ipc::Error::ReviewMismatch => "ReviewMismatch",
        _ => "Unavailable",
    }
}

/// One Operator read/control request or one OperatorWrite mutation against the
/// daemon at `location`. Authorization stays entirely daemon-side.
pub async fn operator_at(
    location: &precept_ipc::Location,
    method: &str,
    params: Value,
    mutation: Option<&Mutation>,
) -> Result<Value, &'static str> {
    use precept_ipc::operator;
    match mutation {
        Some(mutation) => operator::mutate(location, mutation).await,
        None => operator::control(location, method, params).await,
    }
    .map_err(operator_error)
}

/// `project.add` / `project.remove` against the daemon at `location`, with the
/// write credential. Authorization stays entirely daemon-side.
pub async fn project_write_at(
    location: &precept_ipc::Location,
    method: &str,
    params: Value,
) -> Result<Value, &'static str> {
    precept_ipc::operator::project_write(location, method, params)
        .await
        .map_err(operator_error)
}

impl crate::native::Inputs {
    /// A project-set request: `project.check` / `profile.startup.forget`
    /// (Operator) or `project.add` / `project.remove` (OperatorWrite), locally
    /// or through the WSL bridge. Explicit user actions, so a lost bridge may be
    /// restarted. Only personal-sync apply has durable operation-id settlement;
    /// other lost writes remain unavailable until the operator inspects state.
    pub fn project_call(&self, method: &str, params: Value) -> Result<Value, &'static str> {
        use crate::bridge::{CallError, Op, PROJECT_WRITES};
        let write = PROJECT_WRITES.contains(&method);
        if !write && !crate::bridge::CONTROL_METHODS.contains(&method) {
            return Err("Unsupported");
        }
        if self.wsl_distribution.is_some() {
            let Ok(bridge) = self.wsl_bridge(true) else {
                return Err("Unavailable");
            };
            let op = if write {
                Op::ProjectWrite {
                    method: method.into(),
                    params,
                }
            } else {
                Op::Control {
                    method: method.into(),
                    params,
                }
            };
            return bridge
                .call(op, std::time::Duration::from_secs(30))
                .map_err(|e| match e {
                    CallError::Remote(code) => code,
                    CallError::Lost | CallError::Timeout
                        if write && method == "profile.sync.apply" =>
                    {
                        "OutcomeUnknown"
                    }
                    _ => "Unavailable",
                });
        }
        let Some(runtime_dir) = self.runtime_dir.clone() else {
            return Err("Unauthorized");
        };
        let location = precept_ipc::Location {
            runtime_dir,
            endpoint: self.endpoint.clone().ok_or("Unauthorized")?,
        };
        let runtime = shared_runtime().ok_or("Unavailable")?;
        if write {
            runtime.block_on(project_write_at(&location, method, params))
        } else {
            runtime.block_on(operator_at(&location, method, params, None))
        }
    }
    pub fn operator_call(&self, request: &Review) -> Result<Value, &'static str> {
        use crate::bridge::{CallError, Op};
        if self.wsl_distribution.is_some() {
            // Operator requests are explicit user actions, so they may restart a
            // lost bridge (e.g. the identical retry after OutcomeUnknown). Session
            // polling never does. Nothing is submitted if the bridge cannot start.
            let Ok(bridge) = self.wsl_bridge(true) else {
                return Err("Unavailable");
            };
            let (op, timeout) = match &request.mutation {
                Some(mutation) => (
                    Op::Mutate {
                        mutation: Box::new(mutation.clone()),
                    },
                    std::time::Duration::from_secs(30),
                ),
                None => {
                    let timeout = if matches!(
                        request.method.as_str(),
                        "profile.sync.export" | "profile.sync.preview"
                    ) {
                        std::time::Duration::from_secs(30)
                    } else {
                        std::time::Duration::from_secs(15)
                    };
                    (
                        Op::Control {
                            method: request.method.clone(),
                            params: request.params.clone(),
                        },
                        timeout,
                    )
                }
            };
            return bridge.call(op, timeout).map_err(|e| match e {
                CallError::Remote(code) => code,
                // Delivered (or possibly delivered) but unanswered: a mutation's
                // effect is unknown. Only an explicit identical retry may settle it.
                CallError::Lost | CallError::Timeout if request.mutation.is_some() => {
                    "OutcomeUnknown"
                }
                _ => "Unavailable",
            });
        }
        let Some(runtime_dir) = self.runtime_dir.clone() else {
            return Err("Unauthorized");
        };
        let location = precept_ipc::Location {
            runtime_dir,
            endpoint: self.endpoint.clone().ok_or("Unauthorized")?,
        };
        shared_runtime().ok_or("Unavailable")?.block_on(operator_at(
            &location,
            &request.method,
            request.params.clone(),
            request.mutation.as_ref(),
        ))
    }
}

/// Shared multi-thread Tokio runtime reused across UI client IPC calls so
/// page switches and operator mutations do not spawn a runtime per call.
pub(crate) fn shared_runtime() -> Option<&'static tokio::runtime::Runtime> {
    static RUNTIME: std::sync::OnceLock<Option<tokio::runtime::Runtime>> =
        std::sync::OnceLock::new();
    RUNTIME
        .get_or_init(|| {
            tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
                .ok()
        })
        .as_ref()
}

pub fn operation_id() -> precept_ipc::Result<String> {
    precept_ipc::operator::operation_id()
}

#[cfg(test)]
mod native_boundary_tests {
    use precept_ui_core::{Model, connection::Target};
    #[test]
    fn offline_never_and_wsl_only_over_a_live_bridge_attempt_operator_ipc() {
        let mut m = Model::fixture();
        m.connection.target = Target::Local;
        m.connection.runtime = std::env::temp_dir().to_str().unwrap().into();
        m.connection.endpoint = "synthetic".into();
        m.operator.open = true;
        let request = m.operator_read("profile.info").unwrap();
        assert_eq!(
            crate::native::Inputs::default().operator_call(&request),
            Err("Unauthorized")
        );
        // Off Windows the WSL transport is unavailable: nothing is submitted.
        let inputs = crate::native::Inputs {
            wsl_distribution: Some("synthetic".into()),
            wsl_user: Some("operator".into()),
            wsl_bridge: Some("/opt/precept-bridge".into()),
            wsl_runtime_dir: Some("/tmp/private".into()),
            wsl_endpoint: Some("/tmp/private/control.sock".into()),
            ..Default::default()
        };
        assert_eq!(inputs.operator_call(&request), Err("Unavailable"));
    }
}
