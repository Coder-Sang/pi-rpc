//! Local non-PTY subprocess lifecycle. No config files or credentials are read
//! by this crate. The executable inherits its environment and controls Pi setup.
use crate::{
    Config, ConnectionInfo, Error, PI_VERSION_REQUIREMENT, PiClient, PiConnection, PiEvents,
    PiProtocol, Result, Transport, VersionSource, version::Expectation,
};
use std::{
    collections::VecDeque,
    ffi::OsString,
    path::PathBuf,
    process::Stdio,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    io::AsyncReadExt,
    process::{Child, Command},
    sync::{oneshot, watch},
    task::JoinHandle,
};

mod auto;
pub use auto::{AutoProcess, spawn_auto, spawn_auto_with_version};

/// Local executable, version admission, diagnostics and RPC connection options.
/// The executable inherits the parent's environment; the host owns isolation.
#[derive(Debug, Clone)]
pub struct ProcessOptions {
    /// Executable path or name resolved through process PATH. Default: `pi`.
    pub executable: PathBuf,
    /// Extra CLI arguments. Do not put secrets here.
    pub args: Vec<OsString>,
    /// Child working directory. None inherits the caller's working directory.
    pub cwd: Option<PathBuf>,
    /// Either [`PI_VERSION_REQUIREMENT`] (the default), a previous fixed
    /// `">=1.1.0, <=1.3.0"`, `">=1.1.0, <=1.4.0"`,
    /// `">=1.3.0, <=1.5.0"` or `">=1.3.0, <=1.5.2"` expression,
    /// or an exact supported release. Each previous expression retains its
    /// original upper bound, intersected with the current supported range.
    /// Both startup methods enforce this expectation;
    /// other expressions are rejected before any child is started.
    /// For Pi-Bolt output this constrains the underlying Pi version, not the
    /// independent Bolt version. A decorated output is not a valid expectation.
    pub expected_version: String,
    /// Deadline for the `--version` probe in [`PiProcess::spawn`].
    /// Ignored by [`PiProcess::spawn_with_version`]; not an RPC readiness deadline.
    pub startup_timeout: Duration,
    /// Retained stderr ring bytes. Default: 64 KiB; zero disables retention.
    /// Stderr is always drained, and explicit diagnostic access can expose sensitive data.
    pub stderr_bytes: usize,
    /// RPC admission, event/UI policy and close limits. Default: [`Config::default`].
    pub connection: Config,
}
impl Default for ProcessOptions {
    fn default() -> Self {
        Self {
            executable: "pi".into(),
            args: Vec::new(),
            cwd: None,
            expected_version: PI_VERSION_REQUIREMENT.into(),
            startup_timeout: Duration::from_secs(5),
            stderr_bytes: 64 * 1024,
            connection: Config::default(),
        }
    }
}
#[derive(Clone)]
pub struct Diagnostics {
    bytes: Arc<Mutex<VecDeque<u8>>>,
}
impl Diagnostics {
    /// Explicit opt-in diagnostic access. Stderr may contain sensitive data.
    /// The SDK never prints/logs this ring automatically.
    pub fn snapshot(&self) -> Vec<u8> {
        self.bytes.lock().unwrap().iter().copied().collect()
    }
}
/// Owns the local child and connection. Cloned PiClient handles never own/kill it.
/// Drop signals termination and cleanup. Explicit terminate also awaits reaping.
pub struct PiProcess<P: PiProtocol> {
    connection: PiConnection<P>,
    diagnostics: Diagnostics,
    kill: Option<oneshot::Sender<()>>,
    supervisor: Option<JoinHandle<()>>,
    exit: watch::Receiver<Option<Error>>,
}
fn base_command(options: &ProcessOptions) -> Command {
    let mut c = Command::new(&options.executable);
    if let Some(cwd) = &options.cwd {
        c.current_dir(cwd);
    }
    c.kill_on_drop(true);
    c
}
async fn bounded_version_read<R: tokio::io::AsyncRead + Unpin>(reader: R) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    reader
        .take(4097)
        .read_to_end(&mut bytes)
        .await
        .map_err(|e| Error::Transport(e.to_string()))?;
    if bytes.len() > 4096 {
        return Err(Error::Protocol(
            "version probe output limit exceeded".into(),
        ));
    }
    Ok(bytes)
}
async fn verify(options: &ProcessOptions) -> Result<String> {
    let expectation = Expectation::new(&options.expected_version)?;
    let mut child = base_command(options)
        .arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| Error::Transport(e.to_string()))?;
    let stdout = child.stdout.take().unwrap();
    let stderr = child.stderr.take().unwrap();
    let result = tokio::time::timeout(options.startup_timeout, async {
        let (out, err, status) = tokio::join!(
            bounded_version_read(stdout),
            bounded_version_read(stderr),
            child.wait()
        );
        let out = out?;
        err?;
        let status = status.map_err(|e| Error::Transport(e.to_string()))?;
        if !status.success() {
            return Err(Error::ProcessExit(status.code()));
        }
        let output = std::str::from_utf8(&out).map_err(|_| Error::Version)?;
        let actual = crate::version::probe_version(output).ok_or(Error::Version)?;
        if !expectation.matches(actual) {
            return Err(Error::Version);
        }
        Ok(actual.to_owned())
    })
    .await;
    match result {
        Ok(r) => {
            if r.is_err() {
                let _ = child.kill().await;
            }
            r
        }
        Err(_) => {
            let _ = child.kill().await;
            Err(Error::Transport("version probe deadline elapsed".into()))
        }
    }
}
impl<P: PiProtocol> PiProcess<P> {
    pub fn info(&self) -> &ConnectionInfo {
        self.connection.info()
    }
    /// Runs only `--version` to verify the supported range and optional exact
    /// version expectation before launching `--mode rpc`.
    /// Accepts canonical Pi output or the complete official Pi-Bolt decoration;
    /// admission and connection metadata use the underlying Pi version.
    /// A concrete [`ProcessOptions::expected_version`] still performs the probe.
    /// Use [`Self::spawn_with_version`] to supply a trusted version without probing.
    pub async fn spawn(options: ProcessOptions) -> Result<(PiClient<P>, PiEvents<P>, Self)> {
        let actual_version = verify(&options).await?;
        Self::spawn_rpc(options, &actual_version, VersionSource::Probed)
    }
    /// Starts RPC using a caller-declared version, without running `--version`.
    ///
    /// The caller guarantees that the executable actually runs this release.
    /// The declaration must be a canonical supported concrete version, without
    /// surrounding whitespace, and satisfy [`ProcessOptions::expected_version`].
    /// Invalid or mismatched versions return [`Error::Version`] before any child
    /// is started. This does not verify the executable's actual version.
    ///
    /// [`ProcessOptions::startup_timeout`] is unused. Like [`Self::spawn`], this
    /// establishes background I/O without sending initialization RPCs or waiting
    /// for application readiness. Process ownership and cleanup are identical.
    pub async fn spawn_with_version(
        options: ProcessOptions,
        declared_version: &str,
    ) -> Result<(PiClient<P>, PiEvents<P>, Self)> {
        let expectation = Expectation::new(&options.expected_version)?;
        if !expectation.matches(declared_version) {
            return Err(Error::Version);
        }
        Self::spawn_rpc(options, declared_version, VersionSource::Declared)
    }
    fn spawn_rpc(
        options: ProcessOptions,
        actual_version: &str,
        source: VersionSource,
    ) -> Result<(PiClient<P>, PiEvents<P>, Self)> {
        if !P::matches_version(actual_version) {
            return Err(Error::Version);
        }
        let mut child = base_command(&options)
            .args(&options.args)
            .args(["--mode", "rpc"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| Error::Transport(e.to_string()))?;
        let reader = child.stdout.take().unwrap();
        let writer = child.stdin.take().unwrap();
        let mut stderr = child.stderr.take().unwrap();
        let (exit_tx, exit) = watch::channel(None);
        let mut transport = Transport::new(reader, writer, actual_version)?;
        transport.info = ConnectionInfo::new(actual_version, source);
        transport.exit = Some(exit.clone());
        let (client, events, connection) = PiConnection::connect(transport, options.connection)?;
        let diagnostics = Diagnostics {
            bytes: Arc::new(Mutex::new(VecDeque::new())),
        };
        let ring = diagnostics.clone();
        let cap = options.stderr_bytes;
        let (kill, kill_rx) = oneshot::channel();
        let mut terminal = connection.terminal_receiver();
        let supervisor = tokio::spawn(async move {
            let drain = tokio::spawn(async move {
                let mut buf = [0u8; 4096];
                while let Ok(n) = stderr.read(&mut buf).await {
                    if n == 0 {
                        break;
                    }
                    let mut bytes = ring.bytes.lock().unwrap();
                    for b in &buf[..n] {
                        if cap > 0 {
                            if bytes.len() == cap {
                                bytes.pop_front();
                            }
                            bytes.push_back(*b);
                        }
                    }
                }
            });
            let reason = tokio::select! {
                status=child.wait()=>status.map(|s|Error::ProcessExit(s.code())).unwrap_or_else(|e|Error::Transport(e.to_string())),
                _=kill_rx=>kill_and_reap(&mut child).await,
                _=terminal.changed()=>kill_and_reap(&mut child).await,
            };
            exit_tx.send_replace(Some(reason));
            // Descendants may keep stderr open. Do not let them leak a drain task.
            let mut drain = drain;
            if tokio::time::timeout(Duration::from_millis(100), &mut drain)
                .await
                .is_err()
            {
                drain.abort();
                let _ = drain.await;
            }
        });
        Ok((
            client,
            events,
            Self {
                connection,
                diagnostics,
                kill: Some(kill),
                supervisor: Some(supervisor),
                exit,
            },
        ))
    }
    pub fn diagnostics(&self) -> Diagnostics {
        self.diagnostics.clone()
    }
    pub fn terminal_reason(&self) -> Option<Error> {
        self.connection.terminal_reason()
    }
    pub async fn wait_terminal(&mut self) -> Error {
        self.connection.wait_terminal().await
    }
    /// Orderly stdin EOF, then wait for child cleanup. Does not send abort.
    pub async fn close(&mut self) -> Error {
        let r = self.connection.close().await;
        if let Some(t) = self.supervisor.take() {
            let _ = t.await;
        }
        r
    }
    /// Explicit forced termination, distinct from abort and queue clearing.
    pub async fn terminate(&mut self) -> Error {
        self.connection.fail(Error::Terminated);
        if let Some(k) = self.kill.take() {
            let _ = k.send(());
        }
        if let Some(t) = self.supervisor.take() {
            let _ = t.await;
        }
        self.exit.borrow().clone().unwrap_or(Error::Terminated)
    }
    pub fn process_exit(&self) -> Option<Error> {
        self.exit.borrow().clone()
    }
}
async fn kill_and_reap(child: &mut Child) -> Error {
    let _ = child.start_kill();
    child
        .wait()
        .await
        .map(|s| Error::ProcessExit(s.code()))
        .unwrap_or_else(|e| Error::Transport(e.to_string()))
}
impl<P: PiProtocol> Drop for PiProcess<P> {
    fn drop(&mut self) {
        if let Some(k) = self.kill.take() {
            let _ = k.send(());
        } /* supervisor remains alive to reap the child */
    }
}
