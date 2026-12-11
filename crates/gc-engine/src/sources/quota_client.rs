//! Unix host-backed Antigravity quota fetching.
use super::{
    QuotaFetcher,
    quota_command::{child_environment, resolve_agy},
    quota_exec::{CommandOutput, run_command},
};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    time::Duration,
};

/// A blocking quota client. Run on [`super::quota_worker::QuotaWorker`], not on the engine tick.
pub struct AgyQuotaFetcher {
    executable: Option<PathBuf>,
    env: BTreeMap<String, String>,
    zone: jiff::tz::TimeZone,
    timeout: Option<Duration>,
}
impl AgyQuotaFetcher {
    /// Construct from explicit host inputs, resolving the executable once.
    #[must_use]
    pub fn new(
        env: BTreeMap<String, String>,
        home: &Path,
        executable: Option<PathBuf>,
        zone: jiff::tz::TimeZone,
        timeout: Option<Duration>,
    ) -> Self {
        let executable = executable.or_else(|| resolve_agy(&env, home));
        Self {
            executable,
            env,
            zone,
            timeout,
        }
    }
    /// Read Unicode host environment values without panicking on non-Unicode entries.
    #[must_use]
    pub fn host_environment() -> BTreeMap<String, String> {
        std::env::vars_os()
            .filter_map(|(k, v)| Some((k.into_string().ok()?, v.into_string().ok()?)))
            .collect()
    }
    fn parse(&self, output: &CommandOutput) -> Value {
        let empty = || json!({"available":false,"windows":{}});
        if !output.status.success() {
            return empty();
        }
        serde_json::from_slice::<Value>(&output.stdout)
            .ok()
            .and_then(|value| crate::upstream::quota::parse_quota_in_zone(&value, &self.zone).ok())
            .unwrap_or_else(empty)
    }
    fn fetch_inner(&self) -> Value {
        let empty = || json!({"available":false,"windows":{}});
        let Some(command) = self.executable.as_deref().filter(|path| path.is_absolute()) else {
            return empty();
        };
        let env = child_environment(&self.env, command);
        let Ok(output) = run_command(
            command,
            &["usage", "--json"],
            &env,
            self.timeout.unwrap_or(Duration::from_secs(15)),
            256 * 1024,
        ) else {
            return empty();
        };
        if output.status.success() {
            return self.parse(&output);
        }
        if output.status.code().is_none() || !unsupported_usage(&output.stderr) {
            return empty();
        }
        let Ok(output) = run_command(
            command,
            &["-p", "/usage", "--output-format", "json"],
            &env,
            self.timeout.unwrap_or(Duration::from_secs(45)),
            512 * 1024,
        ) else {
            return empty();
        };
        self.parse(&output)
    }
}
impl QuotaFetcher for AgyQuotaFetcher {
    fn fetch(&mut self) -> Result<Value, Box<dyn std::error::Error + Send + Sync>> {
        Ok(self.fetch_inner())
    }
}
fn unsupported_usage(stderr: &[u8]) -> bool {
    let text = String::from_utf8_lossy(stderr).to_ascii_lowercase();
    text.lines().any(|line| {
        [
            "unexpected argument",
            "unknown command",
            "unknown subcommand",
            "unrecognized command",
            "unrecognized subcommand",
        ]
        .iter()
        .any(|prefix| {
            line.find(prefix)
                .is_some_and(|index| line[index + prefix.len()..].contains("usage"))
        })
    })
}
