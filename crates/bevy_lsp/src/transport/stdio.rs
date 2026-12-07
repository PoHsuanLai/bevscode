//! Stdio transport — spawns the language server as a child process and pipes
//! JSON-RPC over its stdin/stdout. The native default.

use std::process::Stdio;

use bevy_log::debug;
use bevy_tasks::AsyncComputeTaskPool;
use futures::FutureExt;

use super::{BoxedFuture, LspTransport, StderrTail, TransportHandle};
use crate::error::{LspTransportError, StdioStream};

pub struct StdioTransport {
    command: String,
    args: Vec<String>,
}

impl StdioTransport {
    pub fn new(
        command: impl Into<String>,
        args: impl IntoIterator<Item = impl Into<String>>,
    ) -> Self {
        Self {
            command: command.into(),
            args: args.into_iter().map(Into::into).collect(),
        }
    }
}

impl LspTransport for StdioTransport {
    type Reader = async_process::ChildStdout;
    type Writer = async_process::ChildStdin;
    type Connect =
        BoxedFuture<Result<(Self::Reader, Self::Writer, TransportHandle), LspTransportError>>;

    fn connect(self) -> Self::Connect {
        async move {
            #[cfg(debug_assertions)]
            debug!("[LSP] Starting server: {} {:?}", self.command, self.args);

            let mut child = async_process::Command::new(&self.command)
                .args(&self.args)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                // Ensure despawning or dropping LspClient never leaves an orphaned server process.
                .kill_on_drop(true)
                .spawn()?;

            let stdin = child
                .stdin
                .take()
                .ok_or(LspTransportError::MissingStdioStream(StdioStream::Stdin))?;
            let stdout = child
                .stdout
                .take()
                .ok_or(LspTransportError::MissingStdioStream(StdioStream::Stdout))?;
            let stderr = child
                .stderr
                .take()
                .ok_or(LspTransportError::MissingStdioStream(StdioStream::Stderr))?;

            let pool = AsyncComputeTaskPool::get();

            let tail = StderrTail::default();
            let kept = tail.clone();
            let stderr_task = pool.spawn(async move {
                use futures::AsyncBufReadExt;
                let mut reader = futures::io::BufReader::new(stderr);
                let mut line = String::new();
                loop {
                    line.clear();
                    match reader.read_line(&mut line).await {
                        Ok(0) | Err(_) => break,
                        Ok(_) => {
                            let line = line.trim_end();
                            debug!("[LSP stderr] {line}");
                            if !line.is_empty() {
                                kept.push(line);
                            }
                        }
                    }
                }
            });

            let exited = async move {
                let mut child = child;
                let _ = child.status().await;
            }
            .boxed();

            Ok((
                stdout,
                stdin,
                TransportHandle {
                    auxiliary_tasks: vec![stderr_task],
                    exited,
                    client_process_id: Some(std::process::id()),
                    stderr: Some(tail),
                },
            ))
        }
        .boxed()
    }
}
