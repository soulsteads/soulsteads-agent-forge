//! Local typed service-control evidence. This module never runs a command,
//! enumerates a service manager, checks credentials or authorizes a service.
use super::systemd_literal::InvalidServiceValue;
use std::{collections::BTreeMap, fmt, num::NonZeroU32, process::ExitStatus};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ServiceScope {
    User,
    System,
}

impl ServiceScope {
    pub const fn systemd_wanted_by(self) -> &'static str {
        match self {
            Self::User => "default.target",
            Self::System => "multi-user.target",
        }
    }
}

/// Process-level observation, separate from model/app readiness or permission.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ServiceProcessState {
    Unknown,
    Unmanaged,
    Stopped,
    Starting,
    Running,
    Stopping,
    Failed,
}

impl ServiceProcessState {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Unknown => "unknown",
            Self::Unmanaged => "unmanaged",
            Self::Stopped => "stopped",
            Self::Starting => "starting",
            Self::Running => "running",
            Self::Stopping => "stopping",
            Self::Failed => "failed",
        }
    }
}

/// A manager family does not establish authority, discover a peer or select
/// a user/UID. Products must bind it to their approved local adapter.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ManagerKind {
    Systemd,
    Launchd,
}

/// Exact concrete service identity, including the explicitly selected scope.
/// No arbitrary path, process name, launchd domain, manager executable or
/// command-line option is accepted.
#[derive(Clone, Eq, PartialEq)]
pub struct ServiceTarget {
    manager: ManagerKind,
    scope: ServiceScope,
    name: String,
}
impl fmt::Debug for ServiceTarget {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ServiceTarget")
            .field("manager", &self.manager)
            .field("scope", &self.scope)
            .finish_non_exhaustive()
    }
}
impl ServiceTarget {
    pub fn systemd(scope: ServiceScope, unit: &str) -> Result<Self, InvalidServiceValue> {
        let Some(name) = unit.strip_suffix(".service") else {
            return Err(InvalidServiceValue);
        };
        let mut parts = name.split('@');
        let valid_part = |part: &str| {
            part.as_bytes()
                .first()
                .is_some_and(u8::is_ascii_alphanumeric)
                && part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        };
        if unit.len() > 200
            || !parts.next().is_some_and(valid_part)
            || parts.next().is_some_and(|part| !valid_part(part))
            || parts.next().is_some()
        {
            return Err(InvalidServiceValue);
        }
        Ok(Self {
            manager: ManagerKind::Systemd,
            scope,
            name: unit.to_owned(),
        })
    }

    pub fn launchd(scope: ServiceScope, label: &str) -> Result<Self, InvalidServiceValue> {
        let valid_part = |part: &str| {
            part.as_bytes()
                .first()
                .is_some_and(u8::is_ascii_alphanumeric)
                && part
                    .as_bytes()
                    .last()
                    .is_some_and(u8::is_ascii_alphanumeric)
                && part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
        };
        if label.len() > 200 || !label.contains('.') || !label.split('.').all(valid_part) {
            return Err(InvalidServiceValue);
        }
        Ok(Self {
            manager: ManagerKind::Launchd,
            scope,
            name: label.to_owned(),
        })
    }

    pub const fn manager(&self) -> ManagerKind {
        self.manager
    }
    pub const fn scope(&self) -> ServiceScope {
        self.scope
    }
    pub fn name(&self) -> &str {
        &self.name
    }
}

/// Nonzero canonical 32-character lower-case instance evidence, such as
/// systemd's InvocationID. This is not a PID, random proof manufactured by the
/// caller, or authorization. A launchd adapter without independently verified
/// per-instance evidence must leave it absent.
#[derive(Clone, Eq, PartialEq)]
pub struct InvocationId(String);
impl fmt::Debug for InvocationId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("InvocationId(..)")
    }
}
impl InvocationId {
    pub fn new(observed: &str) -> Result<Self, InvalidServiceValue> {
        if observed.len() != 32
            || !observed
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            || observed.bytes().all(|b| b == b'0')
        {
            return Err(InvalidServiceValue);
        }
        Ok(Self(observed.to_owned()))
    }
}

/// A product adapter's process observation. It is not an authentication grant
/// or readiness result. A running observation needs a nonzero PID, but a PID
/// alone never proves a new instance. A stopped observation has no live PID.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ServiceObservation {
    target: ServiceTarget,
    state: ServiceProcessState,
    pid: Option<NonZeroU32>,
    invocation: Option<InvocationId>,
}
impl ServiceObservation {
    pub fn new(
        target: ServiceTarget,
        state: ServiceProcessState,
        pid: Option<NonZeroU32>,
        invocation: Option<InvocationId>,
    ) -> Result<Self, InvalidServiceValue> {
        if (state == ServiceProcessState::Running && pid.is_none())
            || (matches!(
                state,
                ServiceProcessState::Stopped | ServiceProcessState::Unmanaged
            ) && pid.is_some())
        {
            return Err(InvalidServiceValue);
        }
        Ok(Self {
            target,
            state,
            pid,
            invocation,
        })
    }
    pub fn target(&self) -> &ServiceTarget {
        &self.target
    }
    pub const fn state(&self) -> ServiceProcessState {
        self.state
    }
    pub const fn pid(&self) -> Option<NonZeroU32> {
        self.pid
    }
    pub fn invocation(&self) -> Option<&InvocationId> {
        self.invocation.as_ref()
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ServiceReadiness {
    Unknown,
    NotReady,
    Ready,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProbeOutcome {
    Unavailable,
    NotReady,
    Ready,
}
/// Ready must come from a product-qualified probe independently bound to
/// this exact target and invocation, not a port-open observation or response
/// from some unverified listener. The crate does not run or validate a probe.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReadinessEvidence {
    target: ServiceTarget,
    invocation: InvocationId,
    outcome: ProbeOutcome,
}
impl ReadinessEvidence {
    pub fn new(target: ServiceTarget, invocation: InvocationId, outcome: ProbeOutcome) -> Self {
        Self {
            target,
            invocation,
            outcome,
        }
    }
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ServiceStatus {
    observation: ServiceObservation,
    readiness: ServiceReadiness,
}
impl ServiceStatus {
    pub fn new(observation: ServiceObservation, evidence: Option<&ReadinessEvidence>) -> Self {
        let readiness = match evidence {
            Some(e)
                if observation.state == ServiceProcessState::Running
                    && observation.target == e.target
                    && observation.invocation.as_ref() == Some(&e.invocation) =>
            {
                match e.outcome {
                    ProbeOutcome::Unavailable => ServiceReadiness::Unknown,
                    ProbeOutcome::NotReady => ServiceReadiness::NotReady,
                    ProbeOutcome::Ready => ServiceReadiness::Ready,
                }
            }
            _ => ServiceReadiness::Unknown,
        };
        Self {
            observation,
            readiness,
        }
    }
    pub fn observation(&self) -> &ServiceObservation {
        &self.observation
    }
    pub const fn readiness(&self) -> ServiceReadiness {
        self.readiness
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ServiceAction {
    Start,
    Stop,
    Restart,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ActionRefusal {
    ObservationChanged,
    Ineligible,
}
impl fmt::Display for ActionRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::ObservationChanged => "service observation changed",
            Self::Ineligible => "service state does not admit this action",
        })
    }
}
impl std::error::Error for ActionRefusal {}

/// An explicit action and its matching before state; no command is constructed
/// and no permission is granted. The product must verify ownership, current
/// authorization, policy revision and a fresh observation immediately at its
/// actual execution boundary. This comparison alone is not a CAS or lease.
#[derive(Debug, Eq, PartialEq)]
pub struct ServiceActionPlan {
    before: ServiceObservation,
    action: ServiceAction,
}
impl ServiceActionPlan {
    pub fn prepare(
        expected: &ServiceObservation,
        current: &ServiceObservation,
        action: ServiceAction,
    ) -> Result<Self, ActionRefusal> {
        if expected != current {
            return Err(ActionRefusal::ObservationChanged);
        }
        let eligible = match action {
            ServiceAction::Start => {
                matches!(
                    current.state,
                    ServiceProcessState::Stopped | ServiceProcessState::Failed
                ) && current.pid.is_none()
            }
            ServiceAction::Stop | ServiceAction::Restart => {
                current.state == ServiceProcessState::Running
                    && current.pid.is_some()
                    && current.invocation.is_some()
            }
        };
        if !eligible {
            return Err(ActionRefusal::Ineligible);
        }
        Ok(Self {
            before: current.clone(),
            action,
        })
    }
    pub fn before(&self) -> &ServiceObservation {
        &self.before
    }
    pub const fn action(&self) -> ServiceAction {
        self.action
    }
}

/// Only coarse process-result metadata crosses this boundary. The adapter owns
/// execution, timeout, kill/reap, streaming bounds, trusted command selection
/// and actual process identity; never capture an unbounded process in memory
/// and rely on this post hoc classifier to make it safe.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProcessCompletion {
    ExitedSuccess,
    ExitedFailure,
    DeadlineElapsed,
    Unavailable,
}
impl From<ExitStatus> for ProcessCompletion {
    fn from(status: ExitStatus) -> Self {
        if status.success() {
            Self::ExitedSuccess
        } else {
            Self::ExitedFailure
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProcessResult {
    CompletedSuccess,
    CompletedFailure,
    DeadlineElapsed,
    Unavailable,
    OutputLimitExceeded,
}
pub const MAX_PROCESS_OUTPUT_BYTES: usize = 16 * 1024;

pub fn classify_process_result(
    completion: ProcessCompletion,
    stdout_bytes: usize,
    stderr_bytes: usize,
    byte_limit: usize,
) -> ProcessResult {
    if !(1..=MAX_PROCESS_OUTPUT_BYTES).contains(&byte_limit)
        || stdout_bytes
            .checked_add(stderr_bytes)
            .is_none_or(|total| total > byte_limit)
    {
        return ProcessResult::OutputLimitExceeded;
    }
    match completion {
        ProcessCompletion::ExitedSuccess => ProcessResult::CompletedSuccess,
        ProcessCompletion::ExitedFailure => ProcessResult::CompletedFailure,
        ProcessCompletion::DeadlineElapsed => ProcessResult::DeadlineElapsed,
        ProcessCompletion::Unavailable => ProcessResult::Unavailable,
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ActionOutcome {
    /// A matching after observation satisfied the explicit action contract.
    /// This does not qualify product readiness.
    Verified,
    /// The manager process reported failure. Service state may have changed.
    Failed,
    /// Effect unconfirmed. No automatic retry or rollback.
    Unknown,
}

/// Owns the submitted plan and the adapter's bounded process result together,
/// so verification cannot accidentally pair an unrelated process result with
/// a different target or action. It is not a signed authorization or durable
/// idempotency receipt; the product remains responsible for those.
#[derive(Debug, Eq, PartialEq)]
pub struct ServiceActionReceipt {
    plan: ServiceActionPlan,
    result: ProcessResult,
}
impl ServiceActionReceipt {
    pub fn record(plan: ServiceActionPlan, result: ProcessResult) -> Self {
        Self { plan, result }
    }
    pub fn plan(&self) -> &ServiceActionPlan {
        &self.plan
    }
    pub const fn result(&self) -> ProcessResult {
        self.result
    }
    /// A successful exit alone never proves an effect. Start/restart needs
    /// instance evidence in the after observation; restart needs distinct
    /// prior instance evidence too.
    pub fn verify_after(&self, after: Option<&ServiceObservation>) -> ActionOutcome {
        verify_action(&self.plan, self.result, after)
    }
}

fn verify_action(
    plan: &ServiceActionPlan,
    result: ProcessResult,
    after: Option<&ServiceObservation>,
) -> ActionOutcome {
    match result {
        ProcessResult::CompletedFailure => return ActionOutcome::Failed,
        ProcessResult::CompletedSuccess => {}
        _ => return ActionOutcome::Unknown,
    }
    let Some(after) = after.filter(|after| after.target == plan.before.target) else {
        return ActionOutcome::Unknown;
    };
    let verified = match plan.action {
        ServiceAction::Stop => after.state == ServiceProcessState::Stopped && after.pid.is_none(),
        ServiceAction::Start => {
            after.state == ServiceProcessState::Running
                && after.pid.is_some()
                && after.invocation.is_some()
                && after.invocation != plan.before.invocation
        }
        ServiceAction::Restart => {
            after.state == ServiceProcessState::Running
                && after.pid.is_some()
                && after.invocation.is_some()
                && plan.before.invocation.is_some()
                && after.invocation != plan.before.invocation
        }
    };
    if verified {
        ActionOutcome::Verified
    } else {
        ActionOutcome::Unknown
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ObservationError {
    WrongManager,
    UnconfirmedProcess,
    InvalidOutput,
}
impl fmt::Display for ObservationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::WrongManager => "wrong service manager",
            Self::UnconfirmedProcess => "unconfirmed manager result",
            Self::InvalidOutput => "invalid bounded service observation",
        })
    }
}
impl std::error::Error for ObservationError {}

/// Adapter contract for a host's explicitly approved service manager. No
/// adapter implementation, invocation, default method, retry or action loop
/// exists here. A product must recheck authority and freshness before calling
/// its own adapter implementation; no generic privilege is conveyed.
pub trait ServiceManagerAdapter {
    fn observe(&mut self, target: &ServiceTarget) -> Result<ServiceObservation, ObservationError>;
    fn submit(&mut self, plan: ServiceActionPlan) -> ServiceActionReceipt;
}

/// Project a bounded successful systemd show fixture into process evidence.
/// Scope is from the independently approved local adapter, never inferred
/// from output. Only the exact concrete unit is accepted; PID, state and
/// InvocationID are projected. The three additional Manager inventory fields
/// are accepted as opaque optional rows but are NOT qualified by this parser.
/// Do not use it to validate service ownership, unit paths or readiness.
pub fn parse_systemd_observation(
    target: &ServiceTarget,
    result: ProcessResult,
    stdout: &[u8],
) -> Result<ServiceObservation, ObservationError> {
    use ObservationError::InvalidOutput;
    if target.manager != ManagerKind::Systemd {
        return Err(ObservationError::WrongManager);
    }
    if result != ProcessResult::CompletedSuccess {
        return Err(ObservationError::UnconfirmedProcess);
    }
    if stdout.len() > MAX_PROCESS_OUTPUT_BYTES || !stdout.ends_with(b"\n") {
        return Err(InvalidOutput);
    }
    let text = std::str::from_utf8(stdout).map_err(|_| InvalidOutput)?;
    if text.chars().any(|c| c != '\n' && c.is_control()) {
        return Err(InvalidOutput);
    }
    let mut fields = BTreeMap::new();
    for line in text.split_terminator('\n') {
        let (key, value) = line.split_once('=').ok_or(InvalidOutput)?;
        if !matches!(
            key,
            "Id" | "LoadState"
                | "ActiveState"
                | "SubState"
                | "MainPID"
                | "InvocationID"
                | "NRestarts"
                | "UnitFileState"
                | "ActiveEnterTimestampMonotonic"
        ) || fields.insert(key, value).is_some()
        {
            return Err(InvalidOutput);
        }
    }
    let field = |key| fields.get(key).copied().ok_or(InvalidOutput);
    if field("Id")? != target.name || field("LoadState")? != "loaded" {
        return Err(InvalidOutput);
    }
    let raw_pid = field("MainPID")?;
    let pid = raw_pid.parse::<u32>().map_err(|_| InvalidOutput)?;
    if pid.to_string() != raw_pid {
        return Err(InvalidOutput);
    }
    let pid = NonZeroU32::new(pid);
    let raw_invocation = field("InvocationID")?;
    let invocation = match raw_invocation {
        "" | "00000000000000000000000000000000" => None,
        value => Some(InvocationId::new(value).map_err(|_| InvalidOutput)?),
    };
    let active = field("ActiveState")?;
    let sub = field("SubState")?;
    let state = match active {
        "active" if sub == "running" && pid.is_some() && invocation.is_some() => {
            ServiceProcessState::Running
        }
        "inactive" if sub == "dead" && pid.is_none() => ServiceProcessState::Stopped,
        "activating" => ServiceProcessState::Starting,
        "deactivating" => ServiceProcessState::Stopping,
        "failed" if sub == "failed" => ServiceProcessState::Failed,
        _ => ServiceProcessState::Unknown,
    };
    ServiceObservation::new(target.clone(), state, pid, invocation).map_err(|_| InvalidOutput)
}
